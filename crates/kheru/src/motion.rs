//! Movement: how a slide appears, and how what is on it comes, stands out,
//! moves and leaves.
//!
//! The author names an effect by a word. This module checks what was asked
//! for and writes the timeline of the slide. Every effect is written the way
//! PowerPoint writes it when the same effect is chosen there by hand, so
//! that the animation pane shows it under its own name and it can be
//! changed afterwards.

use kheru_ooxml::drawing::{Fill, Line};
use kheru_ooxml::xml::XmlWriter;
use serde_json::{Value, json};

use crate::curve::{CurvePath, PathItem};
use crate::decode::{Cx, Decode, Defs, object, words};
use crate::layout::Builder;
use crate::media::Play;
use crate::scene::{PhKind, Shape, ShapeKind};
use crate::values::OneOrMany;

/// The most effects one element has.
pub const MAX_LIST: usize = 20;
/// The longest an effect lasts or waits, and the longest a slide stays
/// before it moves on by itself, in seconds.
pub const MAX_SECONDS: f64 = 3600.0;
/// The most often an effect is repeated.
pub const MAX_REPEAT: u32 = 1000;
/// The most pieces a path has.
pub const MAX_PATH: usize = 500;

const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
pub(crate) const NS_P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const NS_P159: &str = "http://schemas.microsoft.com/office/powerpoint/2015/09/main";

words! {
    /// How a slide appears.
    pub enum TransitionKind {
        /// The slide is simply there.
        None = "none",
        /// The slide fades in.
        Fade = "fade",
        /// The slide is there at once, as a set transition.
        Cut = "cut",
        /// The slide pushes the one before it out.
        Push = "push",
        /// The slide is uncovered along an edge that moves across.
        Wipe = "wipe",
        /// The slide moves in over the one before it.
        Cover = "cover",
        /// The slide before it moves away and shows this one.
        Uncover = "uncover",
        /// The slide opens from or closes to the middle.
        Split = "split",
        /// The slide appears in small squares.
        Dissolve = "dissolve",
        /// The slide appears in bars.
        Bars = "bars",
        /// The slide appears in a circle that grows.
        Circle = "circle",
        /// The slide before it fades and moves away.
        Reveal = "reveal",
        /// The slide moves in while the background stays.
        Pan = "pan",
        /// The slides turn like a card.
        Flip = "flip",
        /// The slides pass by like pictures in a gallery.
        Gallery = "gallery",
        /// The slides turn like the sides of a cube.
        Cube = "cube",
        /// Things that are on both slides move to their new place.
        Morph = "morph",
    }
}

words! {
    /// An edge of the slide.
    pub enum Edge { Left = "left", Right = "right", Top = "top", Bottom = "bottom" }
}

words! {
    /// Lying or standing.
    pub enum Orientation { Horizontal = "horizontal", Vertical = "vertical" }
}

words! {
    /// Towards the middle or away from it.
    pub enum InOut { In = "in", Out = "out" }
}

words! {
    /// What a morph follows.
    pub enum MorphBy { Object = "object", Word = "word", Letter = "letter" }
}

object! {
    /// How a slide appears, in detail.
    pub struct TransitionParts {
        /// The kind: "fade", "cut", "push", "wipe", "cover", "uncover",
        /// "split", "dissolve", "bars", "circle", "reveal", "pan", "flip",
        /// "gallery", "cube", "morph" or "none".
        pub kind: TransitionKind,
        /// The edge the new slide comes from, for "push", "wipe", "cover",
        /// "uncover", "reveal", "pan", "flip", "gallery" and "cube".
        pub from: Option<Edge>,
        /// Whether a "split" or the "bars" lie or stand.
        pub orientation: Option<Orientation>,
        /// Whether a "split" opens from the middle ("out") or closes to it ("in").
        pub direction: Option<InOut>,
        /// Whether a "fade", "cut" or "reveal" goes through black.
        pub through_black: bool,
        /// What a "morph" follows: "object", "word" or "letter".
        pub by: Option<MorphBy>,
        /// How long the transition takes, in seconds.
        pub duration: Option<Seconds>,
        /// After how many seconds the presentation moves on from this slide by itself.
        pub after: Option<Seconds>,
        /// Whether a click moves on from this slide.
        pub click: bool = true,
    }
    required(kind)
}

/// A time in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Seconds(pub f64);

impl Decode for Seconds {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let s = f64::decode(v, cx)?;
        if !(0.0..=MAX_SECONDS).contains(&s) {
            cx.error(
                format!("a time lies between 0 and {MAX_SECONDS} seconds"),
                None,
            );
            return None;
        }
        Some(Self(s))
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "number", "minimum": 0, "maximum": MAX_SECONDS })
    }
}

/// How often an effect plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Times(pub u32);

impl Decode for Times {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v.as_u64() {
            Some(n) if (1..=u64::from(MAX_REPEAT)).contains(&n) => Some(Self(n as u32)),
            Some(_) => {
                cx.error(format!("an effect plays 1 to {MAX_REPEAT} times"), None);
                None
            }
            None => {
                cx.expected(&format!("a whole number from 1 to {MAX_REPEAT}"), v);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "integer", "minimum": 1, "maximum": MAX_REPEAT })
    }
}

/// How a slide appears: a word such as `"fade"`, or an object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Transition(pub TransitionParts);

impl Decode for Transition {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => TransitionKind::decode(v, cx).map(|kind| {
                Self(TransitionParts {
                    kind,
                    ..TransitionParts::default()
                })
            }),
            other => TransitionParts::decode(other, cx).map(Self),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let kind = TransitionKind::schema(defs);
        let parts = TransitionParts::schema(defs);
        json!({
            "description": "How a slide appears: a word such as \"fade\", or an object with kind, from, duration, after and click.",
            "anyOf": [kind, parts]
        })
    }
}

words! {
    /// What an element does.
    pub enum EffectKind {
        /// It is there at once.
        Appear = "appear",
        /// It fades in.
        Fade = "fade",
        /// It flies in from an edge of the slide.
        FlyIn = "fly_in",
        /// It fades in while it moves a little.
        FloatIn = "float_in",
        /// It is uncovered from one side.
        Wipe = "wipe",
        /// It opens from or closes to its middle.
        Split = "split",
        /// It grows from nothing while it fades in.
        Zoom = "zoom",
        /// It appears in small squares.
        Dissolve = "dissolve",
        /// It is uncovered like by the hand of a clock.
        Wheel = "wheel",
        /// It becomes larger or smaller.
        Grow = "grow",
        /// It turns.
        Spin = "spin",
        /// It flashes softly once.
        Pulse = "pulse",
        /// It rocks from side to side.
        Teeter = "teeter",
        /// It becomes see-through.
        Transparency = "transparency",
        /// It moves along a path.
        Move = "move",
        /// It is gone at once.
        Disappear = "disappear",
        /// It fades out.
        FadeOut = "fade_out",
        /// It flies out to an edge of the slide.
        FlyOut = "fly_out",
        /// It fades out while it moves a little.
        FloatOut = "float_out",
        /// It is covered from one side.
        WipeOut = "wipe_out",
        /// It closes like a "split".
        SplitOut = "split_out",
        /// It shrinks to nothing while it fades out.
        ZoomOut = "zoom_out",
        /// It leaves in small squares.
        DissolveOut = "dissolve_out",
    }
}

impl EffectKind {
    /// Whether the element is not seen before the effect.
    fn enters(self) -> bool {
        matches!(
            self,
            Self::Appear
                | Self::Fade
                | Self::FlyIn
                | Self::FloatIn
                | Self::Wipe
                | Self::Split
                | Self::Zoom
                | Self::Dissolve
                | Self::Wheel
        )
    }

    /// Whether the element is not seen after the effect.
    fn leaves(self) -> bool {
        matches!(
            self,
            Self::Disappear
                | Self::FadeOut
                | Self::FlyOut
                | Self::FloatOut
                | Self::WipeOut
                | Self::SplitOut
                | Self::ZoomOut
                | Self::DissolveOut
        )
    }

    /// How long the effect takes when nothing is said, in thousandths of
    /// a second.
    fn usual(self) -> u32 {
        match self {
            Self::Appear | Self::Disappear | Self::Transparency => 0,
            Self::FloatIn | Self::FloatOut | Self::Teeter => 1000,
            Self::Wheel | Self::Grow | Self::Spin | Self::Move => 2000,
            _ => 500,
        }
    }
}

words! {
    /// When an effect starts.
    pub enum Start {
        /// With the next click.
        Click = "click",
        /// Together with the effect before it.
        With = "with",
        /// When the effect before it is over.
        After = "after",
    }
}

words! {
    /// In how many steps an element is animated.
    pub enum By {
        /// All of it at once.
        Whole = "whole",
        /// Text one paragraph after the other; what lies below a list item
        /// comes with it.
        Paragraph = "paragraph",
        /// One card, figure, step or person after the other.
        Item = "item",
    }
}

object! {
    /// One effect, in detail.
    pub struct EffectParts {
        /// What happens. To come: "appear", "fade", "fly_in", "float_in",
        /// "wipe", "split", "zoom", "dissolve", "wheel". To stand out:
        /// "grow", "spin", "pulse", "teeter", "transparency". To move:
        /// "move". To leave: "disappear", "fade_out", "fly_out",
        /// "float_out", "wipe_out", "split_out", "zoom_out", "dissolve_out".
        pub effect: EffectKind,
        /// The side the element comes from ("fly_in", "float_in"), or the
        /// side a "wipe" or "wipe_out" starts at.
        pub from: Option<Edge>,
        /// The side the element leaves to ("fly_out", "float_out").
        pub to: Option<Edge>,
        /// Whether a "split" lies or stands.
        pub orientation: Option<Orientation>,
        /// Whether a "split" runs from the middle ("out") or to it ("in").
        pub direction: Option<InOut>,
        /// How much: the factor of "grow" (1.5 by default), the degrees of
        /// "spin" (360 by default, less than zero turns the other way), or
        /// how see-through "transparency" makes the element, from 0 to 1.
        pub amount: Option<f64>,
        /// The way of a "move": an outline as a curve has it, in points,
        /// where [0, 0] is the place of the element.
        pub path: Option<CurvePath>,
        /// When the effect starts: with a "click", "with" the effect before
        /// it, or "after" it.
        pub start: Start,
        /// How long the effect waits before it starts, in seconds.
        pub delay: Seconds,
        /// How long the effect takes, in seconds.
        pub duration: Option<Seconds>,
        /// How often the effect plays.
        pub repeat: Times = Times(1),
        /// Whether the effect runs back to where it began each time.
        pub reverse: bool,
        /// In how many steps: "whole", "paragraph" or "item".
        pub by: Option<By>,
        /// A number that sets the order on the slide: lower plays earlier.
        /// Effects with the same number play in the order of the elements.
        pub order: i32,
    }
    required(effect)
}

/// One effect: a word such as `"fade"`, or an object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EffectSpec(pub EffectParts);

impl Decode for EffectSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => EffectKind::decode(v, cx).map(|effect| {
                Self(EffectParts {
                    effect,
                    ..EffectParts::default()
                })
            }),
            other => EffectParts::decode(other, cx).map(Self),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let kind = EffectKind::schema(defs);
        let parts = EffectParts::schema(defs);
        json!({
            "description": "An effect: a word such as \"fade\", or an object with effect, start, delay, duration and more.",
            "anyOf": [kind, parts]
        })
    }
}

/// The effects of an element: one, or several that play one after the other.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Animate {
    /// The effects.
    pub list: Vec<EffectSpec>,
    /// Whether they were written as a list, for the places of problems.
    pub listed: bool,
}

impl Decode for Animate {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if let Value::Array(a) = v
            && a.len() > MAX_LIST
        {
            cx.error(format!("an element has at most {MAX_LIST} effects"), None);
            return None;
        }
        OneOrMany::<EffectSpec>::decode(v, cx).map(|m| Self {
            list: m.0,
            listed: v.is_array(),
        })
    }
    fn schema(defs: &mut Defs) -> Value {
        let item = EffectSpec::schema(defs);
        json!({ "anyOf": [item, { "type": "array", "items": item, "maxItems": MAX_LIST }] })
    }
}

/// How a slide appears, checked and ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    /// The kind; with `None` only the moving on is written.
    pub kind: TransitionKind,
    /// The edge the slide comes from.
    pub from: Edge,
    /// Standing instead of lying.
    pub vertical: bool,
    /// Towards the middle.
    pub inward: bool,
    /// Through black.
    pub black: bool,
    /// What a morph follows.
    pub by: MorphBy,
    /// How long it takes, in thousandths of a second.
    pub duration: Option<u32>,
    /// When the slide moves on by itself, in thousandths of a second.
    pub after: Option<u32>,
    /// Whether a click moves on.
    pub click: bool,
}

/// An effect on a shape, checked and ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// Whether it plays the sound or the film of the shape; then the kind
    /// means nothing.
    pub play: bool,
    /// What happens.
    pub kind: EffectKind,
    /// The side it comes from, goes to or starts at.
    pub edge: Edge,
    /// Standing instead of lying.
    pub vertical: bool,
    /// Towards the middle.
    pub inward: bool,
    /// How much; what that means depends on the kind.
    pub amount: f64,
    /// The way of a move, in the notation of the file.
    pub path: String,
    /// When it starts.
    pub start: Start,
    /// How long it waits, in thousandths of a second.
    pub delay: u32,
    /// How long it takes, in thousandths of a second.
    pub duration: u32,
    /// How often it plays.
    pub repeat: u32,
    /// Whether it runs back each time.
    pub reverse: bool,
    /// Whether the paragraphs of the shape come one after the other.
    pub paragraphs: bool,
    /// The order the author gave.
    pub order: i32,
    /// The order in which the effects were asked for.
    pub seq: u32,
}

impl Effect {
    /// An effect that does nothing yet.
    pub(crate) fn none() -> Self {
        Self {
            play: false,
            kind: EffectKind::Appear,
            edge: Edge::Left,
            vertical: false,
            inward: false,
            amount: 0.0,
            path: String::new(),
            start: Start::Click,
            delay: 0,
            duration: 0,
            repeat: 1,
            reverse: false,
            paragraphs: false,
            order: 0,
            seq: 0,
        }
    }

    /// How long the effect keeps the slide busy.
    fn length(&self) -> u64 {
        let once = u64::from(self.duration) * if self.reverse { 2 } else { 1 };
        u64::from(self.delay) + once * u64::from(self.repeat)
    }
}

fn millis(seconds: f64) -> u32 {
    (seconds * 1000.0).round() as u32
}

/// A number of the path of a move: a share of the slide.
fn share(n: f64) -> String {
    let s = format!("{n:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    match s {
        "" | "-0" => "0".to_owned(),
        other => other.to_owned(),
    }
}

/// Whether a paragraph shows nothing.
fn blank(para: &crate::text::Para) -> bool {
    para.runs.iter().all(|r| match r.kind {
        crate::text::RunKind::Text => r.text.trim().is_empty(),
        crate::text::RunKind::Break => true,
        crate::text::RunKind::SlideNumber | crate::text::RunKind::Math(_) => false,
    })
}

/// Whether the shape is the title or a part of the footer.
fn frame_of_the_slide(shape: &Shape) -> bool {
    match &shape.kind {
        ShapeKind::Text(t) => t.ph.as_ref().is_some_and(|ph| {
            matches!(
                ph.kind,
                PhKind::Title
                    | PhKind::CenterTitle
                    | PhKind::SubTitle
                    | PhKind::Date
                    | PhKind::Footer
                    | PhKind::SlideNumber
            )
        }),
        _ => false,
    }
}

impl Builder<'_> {
    fn seconds(&mut self, value: Option<Seconds>, least: f64, path: &str) -> Option<u32> {
        let v = value?.0;
        if !(least..=MAX_SECONDS).contains(&v) {
            self.error(
                path,
                format!("a time lies between {least} and {MAX_SECONDS} seconds"),
                None,
            );
            return None;
        }
        Some(millis(v))
    }

    /// Checks how a slide appears.
    pub(crate) fn transition(&mut self, spec: &Transition, path: &str) -> Option<Shift> {
        use TransitionKind as K;
        let t = &spec.0;
        let duration = self.seconds(t.duration, 0.01, &format!("{path}/duration"));
        let after = self.seconds(t.after, 0.0, &format!("{path}/after"));
        if t.kind == K::None && duration.is_some() {
            self.warn(
                &format!("{path}/duration"),
                "\"none\" takes no time; \"duration\" is not used",
                None,
            );
        }
        let sides: &[Edge] = match t.kind {
            K::Push | K::Wipe | K::Cover | K::Uncover | K::Pan | K::Cube => {
                &[Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]
            }
            K::Reveal | K::Flip | K::Gallery => &[Edge::Left, Edge::Right],
            _ => &[],
        };
        if let Some(from) = t.from
            && !sides.contains(&from)
        {
            if sides.is_empty() {
                self.warn(
                    &format!("{path}/from"),
                    format!(
                        "\"{}\" comes from no side; \"from\" is not used",
                        t.kind.as_str()
                    ),
                    None,
                );
            } else {
                self.error(
                    &format!("{path}/from"),
                    format!("\"{}\" comes from the left or the right", t.kind.as_str()),
                    None,
                );
                return None;
            }
        }
        for (key, given, fits) in [
            (
                "orientation",
                t.orientation.is_some(),
                matches!(t.kind, K::Split | K::Bars),
            ),
            ("direction", t.direction.is_some(), t.kind == K::Split),
            (
                "through_black",
                t.through_black,
                matches!(t.kind, K::Fade | K::Cut | K::Reveal),
            ),
            ("by", t.by.is_some(), t.kind == K::Morph),
        ] {
            if given && !fits {
                self.warn(
                    &format!("{path}/{key}"),
                    format!("\"{key}\" is not used by \"{}\"", t.kind.as_str()),
                    None,
                );
            }
        }
        if !t.click && after.is_none() {
            self.warn(
                &format!("{path}/click"),
                "the slide moves on neither by a click nor by itself; only the keyboard is left",
                Some("give \"after\" a number of seconds"),
            );
        }
        let usual = if t.kind == K::Wipe {
            Edge::Left
        } else {
            Edge::Right
        };
        // A slide that moves on by itself needs no effect for it.
        if t.kind == K::None && after.is_none() && t.click {
            return None;
        }
        Some(Shift {
            kind: t.kind,
            from: t.from.filter(|f| sides.contains(f)).unwrap_or(usual),
            vertical: t.orientation == Some(Orientation::Vertical),
            inward: t.direction == Some(InOut::In),
            black: t.through_black,
            by: t.by.unwrap_or_default(),
            duration: duration.filter(|_| t.kind != K::None),
            after,
            click: t.click,
        })
    }

    /// Checks one effect. The second value says in how many steps it plays.
    fn effect(&mut self, spec: &EffectSpec, path: &str) -> Option<(Effect, Option<By>)> {
        use EffectKind as K;
        let e = &spec.0;
        let kind = e.effect;
        let word = kind.as_str();
        let mut sound = true;
        let delay = self
            .seconds(Some(e.delay), 0.0, &format!("{path}/delay"))
            .unwrap_or_else(|| {
                sound = false;
                0
            });
        let mut duration = kind.usual();
        if e.duration.is_some() {
            match self.seconds(e.duration, 0.01, &format!("{path}/duration")) {
                Some(_) if duration == 0 => self.warn(
                    &format!("{path}/duration"),
                    format!("\"{word}\" takes no time; \"duration\" is not used"),
                    None,
                ),
                Some(d) => duration = d,
                None => sound = false,
            }
        }
        let (mut repeat, mut reverse) = (e.repeat.0, e.reverse);
        if kind.usual() == 0 && (repeat > 1 || reverse) {
            let key = if repeat > 1 { "repeat" } else { "reverse" };
            self.warn(
                &format!("{path}/{key}"),
                format!("\"{word}\" takes no time; \"{key}\" is not used"),
                None,
            );
            (repeat, reverse) = (1, false);
        }

        // The side.
        let (key, other, sides, usual): (&str, &str, &[Edge], Edge) = match kind {
            K::FlyIn => ("from", "to", &Edge::ALL, Edge::Bottom),
            K::FloatIn => ("from", "to", &[Edge::Top, Edge::Bottom], Edge::Bottom),
            K::Wipe | K::WipeOut => ("from", "to", &Edge::ALL, Edge::Left),
            K::FlyOut => ("to", "from", &Edge::ALL, Edge::Bottom),
            K::FloatOut => ("to", "from", &[Edge::Top, Edge::Bottom], Edge::Bottom),
            _ => ("", "", &[], Edge::Left),
        };
        let (given, wrong) = match key {
            "from" => (e.from, e.to),
            "to" => (e.to, e.from),
            _ => (None, e.from.or(e.to)),
        };
        if wrong.is_some() {
            let name = if key.is_empty() {
                if e.from.is_some() { "from" } else { "to" }
            } else {
                other
            };
            if key.is_empty() {
                self.warn(
                    &format!("{path}/{name}"),
                    format!("\"{word}\" has no side; \"{name}\" is not used"),
                    None,
                );
            } else {
                self.error(
                    &format!("{path}/{name}"),
                    format!("\"{word}\" takes \"{key}\", not \"{name}\""),
                    None,
                );
                sound = false;
            }
        }
        if let Some(side) = given
            && !sides.contains(&side)
        {
            self.error(
                &format!("{path}/{key}"),
                format!("\"{word}\" knows only \"top\" and \"bottom\""),
                None,
            );
            sound = false;
        }
        let split = matches!(kind, K::Split | K::SplitOut);
        for (name, given) in [
            ("orientation", e.orientation.is_some()),
            ("direction", e.direction.is_some()),
        ] {
            if given && !split {
                self.warn(
                    &format!("{path}/{name}"),
                    format!("\"{name}\" is not used by \"{word}\""),
                    None,
                );
            }
        }

        // How much.
        let amount = match (kind, e.amount) {
            (K::Grow, a) => {
                let a = a.unwrap_or(1.5);
                if !(0.05..=20.0).contains(&a) {
                    self.error(
                        &format!("{path}/amount"),
                        "\"grow\" takes a factor from 0.05 to 20",
                        Some("1.5 makes the element half as large again"),
                    );
                    sound = false;
                }
                a
            }
            (K::Spin, a) => {
                let a = a.unwrap_or(360.0);
                if !(-3600.0..=3600.0).contains(&a) || (a * 60_000.0).round() == 0.0 {
                    self.error(
                        &format!("{path}/amount"),
                        "\"spin\" turns by up to 3600 degrees, and not by 0",
                        None,
                    );
                    sound = false;
                }
                a
            }
            (K::Transparency, a) => {
                let a = a.unwrap_or(0.5);
                if !(0.0..=1.0).contains(&a) {
                    self.error(
                        &format!("{path}/amount"),
                        "\"transparency\" lies between 0 and 1",
                        None,
                    );
                    sound = false;
                }
                a
            }
            (_, Some(_)) => {
                self.warn(
                    &format!("{path}/amount"),
                    format!("\"amount\" is not used by \"{word}\""),
                    None,
                );
                0.0
            }
            (_, None) => 0.0,
        };

        // The way.
        let mut way = String::new();
        match (kind, &e.path) {
            (K::Move, Some(p)) => match self.way(p, &format!("{path}/path")) {
                Some(w) => way = w,
                None => sound = false,
            },
            (K::Move, None) => {
                self.error(
                    path,
                    "\"move\" needs a \"path\"",
                    Some("for example \"M 0 0 L 200 0\" to move 200 points to the right"),
                );
                sound = false;
            }
            (_, Some(_)) => self.warn(
                &format!("{path}/path"),
                format!("\"path\" is not used by \"{word}\""),
                Some("the effect that follows a path is \"move\""),
            ),
            (_, None) => {}
        }
        let once = u64::from(duration) * if reverse { 2 } else { 1 };
        if sound && u64::from(delay) + once * u64::from(repeat) > millis(MAX_SECONDS).into() {
            self.error(
                path,
                "an effect takes at most an hour, with its delay and its repeats",
                None,
            );
            sound = false;
        }
        if !sound {
            return None;
        }
        Some((
            Effect {
                play: false,
                kind,
                edge: given.unwrap_or(usual),
                vertical: e.orientation != Some(Orientation::Horizontal),
                inward: e.direction == Some(InOut::In),
                amount,
                path: way,
                start: e.start,
                delay,
                duration,
                repeat,
                reverse,
                paragraphs: false,
                order: e.order,
                seq: 0,
            },
            e.by,
        ))
    }

    /// The way of a move in the notation of the file: shares of the slide,
    /// counted from where the element is.
    fn way(&mut self, path: &CurvePath, at: &str) -> Option<String> {
        let items = path.build();
        if items.len() > MAX_PATH {
            self.error(at, format!("a path has at most {MAX_PATH} pieces"), None);
            return None;
        }
        let (w, h) = (self.design.size.width, self.design.size.height);
        let mut out = String::new();
        let mut moves = 0;
        // Looked at as it is written: what rounds to the start goes nowhere.
        let mut places = std::collections::BTreeSet::new();
        let mut far = false;
        let mut point = |p: crate::curve::Point, out: &mut String| {
            let (x, y) = (p.x / w, p.y / h);
            far |= !(x.abs() <= 10.0 && y.abs() <= 10.0);
            let (x, y) = (share(x), share(y));
            for n in [&x, &y] {
                out.push(' ');
                out.push_str(n);
            }
            if places.len() < 2 {
                places.insert((x, y));
            }
        };
        for item in &items {
            match *item {
                PathItem::Move(p) => {
                    moves += 1;
                    out.push_str(if out.is_empty() { "M" } else { " M" });
                    point(p, &mut out);
                }
                PathItem::Line(p) => {
                    out.push_str(" L");
                    point(p, &mut out);
                }
                PathItem::Cubic(a, b, p) => {
                    out.push_str(" C");
                    point(a, &mut out);
                    point(b, &mut out);
                    point(p, &mut out);
                }
                PathItem::Close => out.push_str(" Z"),
            }
        }
        if places.len() < 2 || moves != 1 || !matches!(items.first(), Some(PathItem::Move(_))) {
            self.error(
                at,
                "a path starts once and then goes somewhere",
                Some("for example \"M 0 0 L 200 0\""),
            );
            return None;
        }
        if far {
            self.error(at, "the path leads too far away from the slide", None);
            return None;
        }
        out.push_str(" E");
        Some(out)
    }

    /// Gives the shapes of an element its effects. `which` are the shapes
    /// of the element, in the order they come on the slide.
    pub(crate) fn animate(
        &mut self,
        animate: &Animate,
        shapes: &mut [Shape],
        which: &[usize],
        path: &str,
    ) {
        for (i, spec) in animate.list.iter().enumerate() {
            let at = if animate.listed {
                format!("{path}/{i}")
            } else {
                path.to_owned()
            };
            let Some((effect, by)) = self.effect(spec, &at) else {
                continue;
            };
            let by = by.unwrap_or_default();
            self.effect_seq += 1;
            let steps = steps(shapes, which, by);
            if by == By::Item && steps.len() < 2 && !which.is_empty() {
                self.warn(
                    &format!("{at}/by"),
                    "the element has no items that could come one after the other",
                    None,
                );
            }
            let mut split = false;
            for (j, step) in steps.iter().enumerate() {
                for (n, &k) in step.iter().enumerate() {
                    let mut e = effect.clone();
                    e.seq = self.effect_seq;
                    e.start = follow(effect.start, j == 0, n == 0);
                    e.paragraphs = by == By::Paragraph && has_paragraphs(&shapes[k]);
                    split |= e.paragraphs;
                    shapes[k].effects.push(e);
                }
            }
            if by == By::Paragraph && !split && steps.len() < 2 && !which.is_empty() {
                self.warn(
                    &format!("{at}/by"),
                    "there are no paragraphs that could come one after the other; the element comes as a whole",
                    None,
                );
            }
        }
    }

    /// Builds the body of a slide up step by step: everything that is not
    /// the title, the footer or decoration, and has no effect of its own.
    /// What has one plays it when its turn comes.
    pub(crate) fn build_up(&mut self, spec: &EffectSpec, shapes: &mut [Shape], path: &str) {
        let built = |s: &Shape| {
            untouched(s)
                && !s.unseen
                && !frame_of_the_slide(s)
                && (!s.decorative || s.part_of.is_some() || is_line(s))
        };
        if !shapes.iter().any(built) {
            self.warn(path, "there is nothing on the slide to build up", None);
            return;
        }
        if !(spec.0.effect.enters()) {
            self.warn(
                &format!("{path}/effect"),
                "a slide is built up with an effect that lets things come, such as \"fade\"",
                None,
            );
        }
        let Some((effect, by)) = self.effect(spec, path) else {
            return;
        };
        let by = by.unwrap_or(By::Paragraph);

        // The order things come in: that of the slide, but a line that
        // means nothing by itself comes with the later of the elements it
        // joins, not before it.
        let place_of = |mark: u32| {
            fn holds(s: &Shape, mark: u32) -> bool {
                s.mark == Some(mark)
                    || matches!(&s.kind, ShapeKind::Group(inner) if inner.iter().any(|s| holds(s, mark)))
            }
            shapes.iter().position(|s| holds(s, mark))
        };
        let mut order: Vec<(usize, bool, usize)> = Vec::new();
        for (i, s) in shapes.iter().enumerate() {
            if !built(s) && s.effects.is_empty() {
                continue;
            }
            let quiet = is_quiet_line(s) && s.effects.is_empty();
            let mut after = i;
            if quiet && let ShapeKind::Line { ends, .. } = &s.kind {
                for (mark, _) in ends.iter().flatten() {
                    after = after.max(place_of(*mark).unwrap_or(i));
                }
            }
            order.push((after, after != i, i));
        }
        order.sort_unstable();

        // Numbered anew, so that effects play in that order.
        let mut renumbered: std::collections::BTreeMap<u32, u32> = Default::default();
        let mut last: Option<usize> = None;
        let mut first = true;
        // Whether anything came before, also by an effect of its own.
        let mut played = false;
        for (_, _, i) in order {
            if !built(&shapes[i]) {
                played = true;
                for e in &mut shapes[i].effects {
                    let next = &mut self.effect_seq;
                    e.seq = *renumbered.entry(e.seq).or_insert_with(|| {
                        *next += 1;
                        *next
                    });
                }
                continue;
            }
            let joins = played && is_quiet_line(&shapes[i])
                || !first
                    && (by == By::Whole || last.is_some_and(|l| together(&shapes[l], &shapes[i])));
            played = true;
            let mut e = effect.clone();
            self.effect_seq += 1;
            e.seq = self.effect_seq;
            e.start = follow(effect.start, first, !joins);
            e.paragraphs = by == By::Paragraph && has_paragraphs(&shapes[i]);
            // What the slide plays by itself plays once it is there.
            for own in &mut shapes[i].effects {
                self.effect_seq += 1;
                own.seq = self.effect_seq;
            }
            shapes[i].effects.insert(0, e);
            if !is_quiet_line(&shapes[i]) {
                last = Some(i);
            }
            first = false;
        }
    }

    /// Checks the effects of a finished slide as a whole.
    pub(crate) fn settle_effects(&mut self, shapes: &mut [Shape], path: &str) {
        // A long path costs as much as several effects.
        let cost = |s: &Shape, e: &Effect| parts(s, e).len() * (1 + e.path.len() / 500);
        let count: usize = shapes
            .iter()
            .flat_map(|s| s.effects.iter().map(move |e| cost(s, e)))
            .sum();
        if count == 0 {
            return;
        }
        self.effects = self.effects.saturating_add(count);
        let most = self.limits.max_effects_per_slide;
        if count > most {
            self.error(
                path,
                format!("the slide plays {count} effects; {most} is the most"),
                Some("animate fewer elements, or whole elements instead of their parts"),
            );
            for shape in shapes.iter_mut() {
                shape.effects.clear();
            }
            return;
        }
        if self.effects > self.limits.max_effects {
            self.stop(
                path,
                format!(
                    "the presentation plays more than {} effects",
                    self.limits.max_effects
                ),
            );
            return;
        }
        self.look_at_order(shapes);
        self.look_at_clips(shapes);
        // Something that leaves before it came, or comes when it is
        // already there, is most often a slip.
        for shape in shapes.iter() {
            let mut seen = true;
            let mut first = true;
            let mut order: Vec<&Effect> = shape.effects.iter().filter(|e| !e.play).collect();
            order.sort_by_key(|e| (e.order, e.seq));
            for e in order {
                if e.kind.enters() {
                    if !first && seen {
                        self.warn(
                            &shape.path,
                            format!(
                                "\"{}\" lets the element come, but it is already there",
                                e.kind.as_str()
                            ),
                            Some("let it leave first, or put the effect that lets it come first"),
                        );
                        break;
                    }
                    seen = true;
                } else if e.kind.leaves() {
                    seen = false;
                }
                first = false;
            }
        }
    }

    /// Nothing waits for a clip whose end is not known.
    fn look_at_clips(&mut self, shapes: &[Shape]) {
        let mut played: Vec<(&Effect, &Shape)> = shapes
            .iter()
            .flat_map(|s| s.effects.iter().map(move |e| (e, s)))
            .collect();
        played.sort_by_key(|(e, _)| (e.order, e.seq));
        let mut endless: Option<&Shape> = None;
        for (e, shape) in played {
            match e.start {
                Start::With => {}
                Start::Click => endless = None,
                Start::After => {
                    if let Some(clip) = endless.take() {
                        self.warn(
                            &clip.path,
                            "the next effect starts \"after\" this one, but when it is over is not known, so it does not wait for it",
                            Some("let the next one start with a click, or give it a \"delay\""),
                        );
                    }
                }
            }
            if e.play && e.duration == 0 {
                endless = Some(shape);
            }
        }
    }

    /// An effect that starts with or after another one means the one
    /// before it. `order` may have put a different one there.
    fn look_at_order(&mut self, shapes: &[Shape]) {
        let mut written: Vec<(&Effect, &Shape)> = shapes
            .iter()
            .flat_map(|s| s.effects.iter().map(move |e| (e, s)))
            .filter(|(e, _)| !e.play)
            .collect();
        if written.iter().all(|(e, _)| e.order == 0) {
            return;
        }
        // Effects with one number belong to one element; the first of them
        // is the one that waits for what is before.
        written.sort_by_key(|(e, _)| e.seq);
        written.dedup_by_key(|(e, _)| e.seq);
        let mut played = written.clone();
        played.sort_by_key(|(e, _)| (e.order, e.seq));
        let before =
            |list: &[(&Effect, &Shape)]| -> std::collections::BTreeMap<u32, Option<(u32, i32)>> {
                let mut last = None;
                list.iter()
                    .map(|(e, _)| (e.seq, last.replace((e.seq, e.order))))
                    .collect()
            };
        let (wrote, plays) = (before(&written), before(&played));
        for (e, shape) in &played {
            if e.start == Start::Click {
                continue;
            }
            let (was, is) = (wrote[&e.seq], plays[&e.seq]);
            // One that was moved itself was meant to find another before it.
            let left = was.is_some_and(|(_, order)| order != e.order) && e.order == 0;
            if was.map(|w| w.0) != is.map(|w| w.0) && (is.is_none() || left) {
                self.warn(
                    &format!("{}/animate", shape.path),
                    if is.is_none() {
                        "\"order\" makes this effect the first one, and it does not wait for a click: the slide starts by itself"
                    } else {
                        "this effect starts with or after the one before it, and \"order\" has put another one there"
                    },
                    Some("give both effects the same \"order\", or let this one start with a click"),
                );
            }
        }
    }
}

/// Whether nobody has said yet how the shape comes.
fn untouched(s: &Shape) -> bool {
    s.effects.iter().all(|e| e.play)
}

fn is_line(s: &Shape) -> bool {
    matches!(s.kind, ShapeKind::Line { .. })
}

/// A line without a description: it means something only with what it joins.
fn is_quiet_line(s: &Shape) -> bool {
    is_line(s) && s.alt.as_deref().is_none_or(str::is_empty)
}

/// Whether two neighbours come together: shapes of one card, or of one step
/// of a timeline. What belongs to no item, such as the line of a timeline,
/// comes with the first one.
fn together(a: &Shape, b: &Shape) -> bool {
    a.part_of.is_some() && a.part_of == b.part_of && (a.item.is_none() || a.item == b.item)
}

/// The steps an element comes in.
fn steps(shapes: &[Shape], which: &[usize], by: By) -> Vec<Vec<usize>> {
    let mut steps: Vec<Vec<usize>> = Vec::new();
    for &k in which {
        match steps.last_mut() {
            Some(step)
                if by == By::Whole
                    || step
                        .last()
                        .is_some_and(|&l| together(&shapes[l], &shapes[k])) =>
            {
                step.push(k);
            }
            _ => steps.push(vec![k]),
        }
    }
    steps
}

/// When a part starts: the first one as the author says, the first of every
/// further step like it, and the rest of a step together with its first.
fn follow(start: Start, first_step: bool, first_of_step: bool) -> Start {
    match (first_of_step, first_step, start) {
        (false, ..) => Start::With,
        (true, true, s) => s,
        (true, false, Start::Click) => Start::Click,
        (true, false, _) => Start::After,
    }
}

/// Whether the shape holds paragraphs that can come one after the other.
/// Text of its own does; a figure or a card stays in one piece.
fn has_paragraphs(s: &Shape) -> bool {
    s.part_of.is_none()
        && s.item.is_none()
        && s.text()
            .is_some_and(|t| t.paras.iter().filter(|p| !blank(p)).count() > 1)
}

/// Whether a shape is seen without its text.
fn has_back(s: &Shape) -> bool {
    match &s.kind {
        ShapeKind::Text(t) => {
            t.fill.as_ref().is_some_and(|f| *f != Fill::None)
                || t.line.as_ref().is_some_and(|l| *l != Line::none())
        }
        _ => false,
    }
}

/// What an effect acts on one after the other, each with how deep it lies
/// below the first paragraph of its list item.
fn parts(shape: &Shape, effect: &Effect) -> Vec<(Part, u8)> {
    let Some(text) = shape.text().filter(|_| effect.paragraphs) else {
        return vec![(Part::All, 0)];
    };
    let mut out = Vec::new();
    if has_back(shape) {
        out.push((Part::Back, 0));
    }
    out.extend(
        text.paras
            .iter()
            .enumerate()
            .filter(|(_, p)| !blank(p))
            .map(|(i, p)| (Part::Para(i as u32), p.depth)),
    );
    out
}

impl Edge {
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    /// The letter of the direction a thing moves in that comes from here.
    fn towards(self) -> &'static str {
        match self {
            Self::Left => "r",
            Self::Right => "l",
            Self::Top => "d",
            Self::Bottom => "u",
        }
    }
}

/// Writes how a slide appears.
pub fn write_transition(w: &mut XmlWriter, t: &Shift) {
    use TransitionKind as K;
    let newer = matches!(
        t.kind,
        K::Reveal | K::Pan | K::Flip | K::Gallery | K::Cube | K::Morph
    );
    let speed = match t.duration {
        Some(d) if d <= 500 => "fast",
        Some(d) if d <= 750 => "med",
        Some(_) => "slow",
        None => "med",
    };
    let head = |w: &mut XmlWriter, rich: bool| {
        w.start("p:transition").attr("spd", speed);
        if rich && let Some(d) = t.duration {
            if t.kind == K::Morph {
                w.attr("xmlns:p14", NS_P14);
            }
            w.attr("p14:dur", d);
        }
        if !t.click {
            w.attr("advClick", "0");
        }
        if let Some(a) = t.after {
            w.attr("advTm", a);
        }
    };
    let black = |w: &mut XmlWriter| {
        if t.black {
            w.attr("thruBlk", "1");
        }
    };
    let classic = |w: &mut XmlWriter| {
        match t.kind {
            K::Fade => {
                w.start("p:fade");
                black(w);
            }
            K::Cut => {
                w.start("p:cut");
                black(w);
            }
            K::Push => {
                w.start("p:push").attr("dir", t.from.towards());
            }
            K::Wipe => {
                w.start("p:wipe").attr("dir", t.from.towards());
            }
            K::Cover => {
                w.start("p:cover").attr("dir", t.from.towards());
            }
            K::Uncover => {
                w.start("p:pull").attr("dir", t.from.towards());
            }
            K::Split => {
                w.start("p:split")
                    .attr("orient", if t.vertical { "vert" } else { "horz" })
                    .attr("dir", if t.inward { "in" } else { "out" });
            }
            K::Dissolve => {
                w.start("p:dissolve");
            }
            K::Bars => {
                w.start("p:randomBar")
                    .attr("dir", if t.vertical { "vert" } else { "horz" });
            }
            K::Circle => {
                w.start("p:circle");
            }
            // What an older program shows in place of a newer effect.
            K::Reveal | K::Pan | K::Flip | K::Gallery | K::Cube | K::Morph => {
                w.start("p:fade");
            }
            K::None => return,
        }
        w.end();
    };
    if !newer && t.duration.is_none() {
        head(w, false);
        classic(w);
        w.end();
        return;
    }
    w.start("mc:AlternateContent").attr("xmlns:mc", NS_MC);
    w.start("mc:Choice");
    if t.kind == K::Morph {
        w.attr("xmlns:p159", NS_P159).attr("Requires", "p159");
    } else {
        w.attr("xmlns:p14", NS_P14).attr("Requires", "p14");
    }
    head(w, true);
    match t.kind {
        K::Reveal => {
            w.start("p14:reveal");
            black(w);
            w.attr("dir", t.from.towards()).end();
        }
        K::Pan => {
            w.start("p14:pan").attr("dir", t.from.towards()).end();
        }
        K::Flip => {
            w.start("p14:flip").attr("dir", t.from.towards()).end();
        }
        K::Gallery => {
            w.start("p14:gallery").attr("dir", t.from.towards()).end();
        }
        K::Cube => {
            w.start("p14:prism").attr("dir", t.from.towards()).end();
        }
        K::Morph => {
            w.start("p159:morph")
                .attr(
                    "option",
                    match t.by {
                        MorphBy::Object => "byObject",
                        MorphBy::Word => "byWord",
                        MorphBy::Letter => "byChar",
                    },
                )
                .end();
        }
        _ => classic(w),
    }
    w.end(); // p:transition
    w.end(); // mc:Choice
    w.start("mc:Fallback");
    head(w, false);
    classic(w);
    w.end();
    w.end();
    w.end();
}

/// What an effect acts on: a shape, or one paragraph of it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Target {
    shape: u32,
    part: Part,
}

/// The part of a shape an effect acts on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    /// The whole shape.
    All,
    /// The shape without its text.
    Back,
    /// One paragraph.
    Para(u32),
}

/// One entry of the timeline.
struct Item<'a> {
    target: Target,
    effect: &'a Effect,
    start: Start,
    /// The number that ties the entry to the build list, for shapes that
    /// have one.
    group: Option<u32>,
}

/// A start or end value of a property.
enum Val<'a> {
    Text(&'a str),
    Number(f64),
}

/// Writes the pieces of the timeline and numbers its nodes.
struct Timeline<'w> {
    w: &'w mut XmlWriter,
    next: u32,
}

impl Timeline<'_> {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn target(&mut self, t: Target) {
        self.w.start("p:tgtEl");
        self.w.start("p:spTgt").attr("spid", t.shape);
        match t.part {
            Part::All => {}
            Part::Back => {
                self.w.start("p:bg").end();
            }
            Part::Para(p) => {
                self.w.start("p:txEl");
                self.w.start("p:pRg").attr("st", p).attr("end", p).end();
                self.w.end();
            }
        }
        self.w.end();
        self.w.end();
    }

    fn attr_names(&mut self, names: &[&str]) {
        self.w.start("p:attrNameLst");
        for n in names {
            self.w.text_elem("p:attrName", n);
        }
        self.w.end();
    }

    fn delay(&mut self, ms: u32) {
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("delay", ms).end();
        self.w.end();
    }

    /// Tells a sound or a film what to do.
    fn call(&mut self, shape: u32, what: &str, millis: u32) {
        let id = self.id();
        self.w.start("p:cmd").attr("type", "call").attr("cmd", what);
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", millis.max(1))
            .attr("fill", "hold")
            .end();
        self.target(Target {
            shape,
            part: Part::All,
        });
        self.w.end();
        self.w.end();
    }

    /// A moment at which a click on a shape counts.
    fn on_click(&mut self, list: &str, shape: u32) {
        self.w.start(list);
        self.w
            .start("p:cond")
            .attr("evt", "onClick")
            .attr("delay", 0);
        self.target(Target {
            shape,
            part: Part::All,
        });
        self.w.end();
        self.w.end();
    }

    /// What a click on a sound or a film does: it plays, or it pauses.
    fn pressed(&mut self, shape: u32, play: &Play) {
        let id = self.id();
        self.w
            .start("p:seq")
            .attr("concurrent", 1)
            .attr("nextAc", "seek");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("restart", "whenNotActive")
            .attr("fill", "hold")
            .attr("evtFilter", "cancelBubble")
            .attr("nodeType", "interactiveSeq");
        self.on_click("p:stCondLst", shape);
        self.w
            .start("p:endSync")
            .attr("evt", "end")
            .attr("delay", 0);
        self.w.start("p:rtn").attr("val", "all").end();
        self.w.end();
        for _ in 0..2 {
            self.w.start("p:childTnLst");
            let id = self.id();
            self.w.start("p:par");
            self.w.start("p:cTn").attr("id", id).attr("fill", "hold");
            self.delay(0);
        }
        self.w.start("p:childTnLst");
        let id = self.id();
        self.w.start("p:par");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("presetID", if play.video { 2 } else { 1 })
            .attr("presetClass", "mediacall")
            .attr("presetSubtype", 0)
            .attr("fill", "hold")
            .attr("nodeType", "clickEffect");
        self.delay(0);
        self.w.start("p:childTnLst");
        if play.video {
            self.call(shape, "togglePause", 1);
        } else {
            self.call(shape, "playFrom(0.0)", play.millis.unwrap_or(1));
        }
        self.w.end();
        for _ in 0..3 {
            // The time node, what holds it, and the list it is in.
            self.w.end();
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.on_click("p:nextCondLst", shape);
        self.w.end();
    }

    /// The player of a sound or a film.
    fn player(&mut self, shape: u32, play: &Play) {
        self.w.start(if play.video { "p:video" } else { "p:audio" });
        if play.full_screen {
            self.w.attr("fullScrn", 1);
        }
        self.w.start("p:cMediaNode").attr("vol", play.volume);
        if play.muted {
            self.w.attr("mute", 1);
        }
        if play.slides > 1 {
            self.w.attr("numSld", play.slides);
        }
        if play.hidden {
            self.w.attr("showWhenStopped", 0);
        }
        let id = self.id();
        self.w.start("p:cTn").attr("id", id);
        if play.looped {
            self.w.attr("repeatCount", "indefinite");
        }
        self.w
            .attr("fill", if play.rewind { "remove" } else { "hold" })
            .attr("display", 0);
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("delay", "indefinite").end();
        self.w.end();
        if !play.video {
            self.w.start("p:endCondLst");
            self.w
                .start("p:cond")
                .attr("evt", "onStopAudio")
                .attr("delay", 0);
            self.w.start("p:tgtEl");
            self.w.start("p:sldTgt").end();
            self.w.end();
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.target(Target {
            shape,
            part: Part::All,
        });
        self.w.end();
        self.w.end();
    }

    /// Sets a property at a moment.
    fn set(&mut self, t: Target, name: &str, value: &str, at: u32) {
        let id = self.id();
        self.w.start("p:set");
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", 1)
            .attr("fill", "hold");
        self.delay(at);
        self.w.end();
        self.target(t);
        self.attr_names(&[name]);
        self.w.end();
        self.w.start("p:to");
        self.w.start("p:strVal").attr("val", value).end();
        self.w.end();
        self.w.end();
    }

    /// Lets the shape come or go through a filter such as a fade.
    fn filter(&mut self, t: Target, coming: bool, filter: &str, dur: u32) {
        let id = self.id();
        self.w
            .start("p:animEffect")
            .attr("transition", if coming { "in" } else { "out" })
            .attr("filter", filter);
        self.w.start("p:cBhvr");
        self.w.start("p:cTn").attr("id", id).attr("dur", dur).end();
        self.target(t);
        self.w.end();
        self.w.end();
    }

    /// Runs a property from one value to another.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        t: Target,
        name: &str,
        additive: bool,
        hold: bool,
        dur: u32,
        from: Val,
        to: Val,
    ) {
        let id = self.id();
        self.w
            .start("p:anim")
            .attr("calcmode", "lin")
            .attr("valueType", "num");
        self.w.start("p:cBhvr");
        if additive {
            self.w.attr("additive", "base");
        }
        self.w.start("p:cTn").attr("id", id).attr("dur", dur);
        if hold {
            self.w.attr("fill", "hold");
        }
        self.w.end();
        self.target(t);
        self.attr_names(&[name]);
        self.w.end();
        self.w.start("p:tavLst");
        for (tm, v) in [(0, from), (100_000, to)] {
            self.w.start("p:tav").attr("tm", tm);
            self.w.start("p:val");
            match v {
                Val::Text(s) => self.w.start("p:strVal").attr("val", s).end(),
                Val::Number(n) => self.w.start("p:fltVal").attr("val", n).end(),
            };
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.w.end();
    }

    /// Turns the shape by sixty-thousandths of a degree.
    fn turn(&mut self, t: Target, by: i64, dur: u32, at: Option<u32>) {
        let id = self.id();
        self.w.start("p:animRot").attr("by", by);
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", dur)
            .attr("fill", "hold");
        if let Some(at) = at {
            self.delay(at);
        }
        self.w.end();
        self.target(t);
        self.attr_names(&["r"]);
        self.w.end();
        self.w.end();
    }

    /// Makes the shape larger or smaller by thousandths of a percent.
    fn scale(&mut self, t: Target, by: u32, dur: u32, back: bool) {
        let id = self.id();
        self.w.start("p:animScale");
        self.w.start("p:cBhvr");
        self.w.start("p:cTn").attr("id", id).attr("dur", dur);
        if back {
            self.w.attr("autoRev", "1");
        }
        self.w.attr("fill", "hold").end();
        self.target(t);
        self.w.end();
        self.w.start("p:by").attr("x", by).attr("y", by).end();
        self.w.end();
    }

    /// What the effect does, as PowerPoint writes it.
    fn behaviours(&mut self, t: Target, e: &Effect) {
        use EffectKind as K;
        if e.play {
            return self.call(t.shape, "playFrom(0.0)", e.duration);
        }
        let d = e.duration.max(2);
        let last = d - 1;
        match e.kind {
            K::Appear => self.set(t, "style.visibility", "visible", 0),
            K::Fade => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "fade", d);
            }
            K::FlyIn => {
                self.set(t, "style.visibility", "visible", 0);
                let x = match e.edge {
                    Edge::Left => "0-#ppt_w/2",
                    Edge::Right => "1+#ppt_w/2",
                    _ => "#ppt_x",
                };
                let y = match e.edge {
                    Edge::Top => "0-#ppt_h/2",
                    Edge::Bottom => "1+#ppt_h/2",
                    _ => "#ppt_y",
                };
                self.run(t, "ppt_x", true, true, d, Val::Text(x), Val::Text("#ppt_x"));
                self.run(t, "ppt_y", true, true, d, Val::Text(y), Val::Text("#ppt_y"));
            }
            K::FloatIn => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "fade", d);
                let y = if e.edge == Edge::Top {
                    "#ppt_y-.1"
                } else {
                    "#ppt_y+.1"
                };
                self.run(
                    t,
                    "ppt_x",
                    false,
                    true,
                    d,
                    Val::Text("#ppt_x"),
                    Val::Text("#ppt_x"),
                );
                self.run(
                    t,
                    "ppt_y",
                    false,
                    true,
                    d,
                    Val::Text(y),
                    Val::Text("#ppt_y"),
                );
            }
            K::Wipe => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, wipe(e.edge), d);
            }
            K::Split => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, barn(e), d);
            }
            K::Zoom => {
                self.set(t, "style.visibility", "visible", 0);
                self.run(
                    t,
                    "ppt_w",
                    false,
                    true,
                    d,
                    Val::Number(0.0),
                    Val::Text("#ppt_w"),
                );
                self.run(
                    t,
                    "ppt_h",
                    false,
                    true,
                    d,
                    Val::Number(0.0),
                    Val::Text("#ppt_h"),
                );
                self.filter(t, true, "fade", d);
            }
            K::Dissolve => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "dissolve", d);
            }
            K::Wheel => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "wheel(1)", d);
            }
            K::Grow => {
                let by = (e.amount * 100_000.0).round() as u32;
                self.scale(t, by, d, false);
            }
            K::Spin => {
                let by = (e.amount * 60_000.0).round() as i64;
                self.turn(t, by, d, None);
            }
            K::Pulse => {
                let id = self.id();
                self.w
                    .start("p:animEffect")
                    .attr("transition", "out")
                    .attr("filter", "fade");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", d)
                    .attr("tmFilter", "0, 0; .2, .5; .8, .5; 1, 0")
                    .end();
                self.target(t);
                self.w.end();
                self.w.end();
                self.scale(t, 105_000, (d / 2).max(1), true);
            }
            K::Teeter => {
                let u = (d / 10).max(1);
                self.turn(t, 120_000, u, Some(0));
                self.turn(t, -240_000, 2 * u, Some(2 * u));
                self.turn(t, 240_000, 2 * u, Some(4 * u));
                self.turn(t, -240_000, 2 * u, Some(6 * u));
                self.turn(t, 120_000, 2 * u, Some(8 * u));
            }
            K::Transparency => {
                let opacity = share(1.0 - e.amount);
                let id = self.id();
                self.w.start("p:set");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", "indefinite")
                    .end();
                self.target(t);
                self.attr_names(&["style.opacity"]);
                self.w.end();
                self.w.start("p:to");
                self.w.start("p:strVal").attr("val", &opacity).end();
                self.w.end();
                self.w.end();
                let id = self.id();
                self.w
                    .start("p:animEffect")
                    .attr("filter", "image")
                    .attr("prLst", format!("opacity: {opacity}"));
                self.w.start("p:cBhvr").attr("rctx", "IE");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", "indefinite")
                    .end();
                self.target(t);
                self.w.end();
                self.w.end();
            }
            K::Move => {
                let id = self.id();
                self.w
                    .start("p:animMotion")
                    .attr("origin", "layout")
                    .attr("path", &e.path)
                    .attr("pathEditMode", "relative")
                    .attr("ptsTypes", "");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", d)
                    .attr("fill", "hold")
                    .end();
                self.target(t);
                self.attr_names(&["ppt_x", "ppt_y"]);
                self.w.end();
                self.w.end();
            }
            K::Disappear => self.set(t, "style.visibility", "hidden", 0),
            K::FadeOut => {
                self.filter(t, false, "fade", d);
                self.set(t, "style.visibility", "hidden", last);
            }
            K::FlyOut => {
                let x = match e.edge {
                    Edge::Left => "0-ppt_w/2",
                    Edge::Right => "1+ppt_w/2",
                    _ => "ppt_x",
                };
                let y = match e.edge {
                    Edge::Top => "0-ppt_h/2",
                    Edge::Bottom => "1+ppt_h/2",
                    _ => "ppt_y",
                };
                self.run(t, "ppt_x", true, false, d, Val::Text("ppt_x"), Val::Text(x));
                self.run(t, "ppt_y", true, false, d, Val::Text("ppt_y"), Val::Text(y));
                self.set(t, "style.visibility", "hidden", last);
            }
            K::FloatOut => {
                self.filter(t, false, "fade", d);
                let y = if e.edge == Edge::Top {
                    "ppt_y-.1"
                } else {
                    "ppt_y+.1"
                };
                self.run(
                    t,
                    "ppt_x",
                    false,
                    false,
                    d,
                    Val::Text("ppt_x"),
                    Val::Text("ppt_x"),
                );
                self.run(
                    t,
                    "ppt_y",
                    false,
                    false,
                    d,
                    Val::Text("ppt_y"),
                    Val::Text(y),
                );
                self.set(t, "style.visibility", "hidden", last);
            }
            K::WipeOut => {
                self.filter(t, false, wipe(e.edge), d);
                self.set(t, "style.visibility", "hidden", last);
            }
            K::SplitOut => {
                self.filter(t, false, barn(e), d);
                self.set(t, "style.visibility", "hidden", last);
            }
            K::ZoomOut => {
                self.run(
                    t,
                    "ppt_w",
                    false,
                    false,
                    d,
                    Val::Text("ppt_w"),
                    Val::Number(0.0),
                );
                self.run(
                    t,
                    "ppt_h",
                    false,
                    false,
                    d,
                    Val::Text("ppt_h"),
                    Val::Number(0.0),
                );
                self.filter(t, false, "fade", d);
                self.set(t, "style.visibility", "hidden", last);
            }
            K::DissolveOut => {
                self.filter(t, false, "dissolve", d);
                self.set(t, "style.visibility", "hidden", last);
            }
        }
    }
}

fn wipe(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "wipe(left)",
        Edge::Right => "wipe(right)",
        Edge::Top => "wipe(up)",
        Edge::Bottom => "wipe(down)",
    }
}

fn barn(e: &Effect) -> &'static str {
    match (e.inward, e.vertical) {
        (true, true) => "barn(inVertical)",
        (true, false) => "barn(inHorizontal)",
        (false, true) => "barn(outVertical)",
        (false, false) => "barn(outHorizontal)",
    }
}

/// The numbers PowerPoint knows the effect by: its preset, its class and
/// the variant.
fn preset(e: &Effect) -> (u32, &'static str, u32) {
    use EffectKind as K;
    let side = match e.edge {
        Edge::Top => 1,
        Edge::Right => 2,
        Edge::Bottom => 4,
        Edge::Left => 8,
    };
    let split = match (e.inward, e.vertical) {
        (true, true) => 21,
        (true, false) => 26,
        (false, true) => 37,
        (false, false) => 42,
    };
    let float = if e.edge == Edge::Top { 47 } else { 42 };
    if e.play {
        return (1, "mediacall", 0);
    }
    match e.kind {
        K::Appear => (1, "entr", 0),
        K::Fade => (10, "entr", 0),
        K::FlyIn => (2, "entr", side),
        K::FloatIn => (float, "entr", 0),
        K::Wipe => (22, "entr", side),
        K::Split => (16, "entr", split),
        K::Zoom => (53, "entr", 16),
        K::Dissolve => (9, "entr", 0),
        K::Wheel => (21, "entr", 1),
        K::Grow => (6, "emph", 0),
        K::Spin => (8, "emph", 0),
        K::Pulse => (26, "emph", 0),
        K::Teeter => (32, "emph", 0),
        K::Transparency => (9, "emph", 0),
        K::Move => (0, "path", 0),
        K::Disappear => (1, "exit", 0),
        K::FadeOut => (10, "exit", 0),
        K::FlyOut => (2, "exit", side),
        K::FloatOut => (float, "exit", 0),
        K::WipeOut => (22, "exit", side),
        K::SplitOut => (16, "exit", split),
        K::ZoomOut => (53, "exit", 32),
        K::DissolveOut => (9, "exit", 0),
    }
}

/// Writes the timeline of a slide. `shapes` are the shapes that lie
/// directly on the slide, each with the number it has in the file.
pub fn write_timing(w: &mut XmlWriter, shapes: &[(u32, &Shape)]) {
    // What plays, in the order it plays.
    let mut items: Vec<Item> = Vec::new();
    // The build list: shape, group, whether by paragraph, and whether the
    // box takes part.
    let mut builds: Vec<(u32, u32, bool, bool)> = Vec::new();
    for &(id, shape) in shapes {
        let own = matches!(shape.kind, ShapeKind::Text(_));
        for (g, effect) in shape.effects.iter().enumerate() {
            let group = own.then_some(g as u32);
            let parts = parts(shape, effect);
            let top = parts
                .iter()
                .filter(|p| matches!(p.0, Part::Para(_)))
                .map(|p| p.1)
                .min()
                .unwrap_or(0);
            // The box comes together with its first paragraph.
            let first_text = usize::from(parts[0].0 == Part::Back);
            for (n, (part, depth)) in parts.iter().enumerate() {
                let start = follow(
                    effect.start,
                    n == 0,
                    n == 0 || (n > first_text && *depth <= top),
                );
                items.push(Item {
                    target: Target {
                        shape: id,
                        part: *part,
                    },
                    effect,
                    start,
                    group,
                });
            }
            if let Some(g) = group {
                builds.push((
                    id,
                    g,
                    effect.paragraphs,
                    !effect.paragraphs || first_text == 1,
                ));
            }
        }
    }
    let players: Vec<(u32, &Play)> = shapes
        .iter()
        .filter_map(|(id, s)| s.play().map(|p| (*id, p)))
        .collect();
    if items.is_empty() && players.is_empty() {
        return;
    }
    items.sort_by_key(|i| (i.effect.order, i.effect.seq));

    // Clicks, and within a click the moments at which things start.
    let mut clicks: Vec<Vec<Vec<&Item>>> = Vec::new();
    for item in &items {
        match item.start {
            Start::Click => clicks.push(vec![vec![item]]),
            Start::After => match clicks.last_mut() {
                Some(click) => click.push(vec![item]),
                None => clicks.push(vec![vec![item]]),
            },
            Start::With => match clicks.last_mut().and_then(|c| c.last_mut()) {
                Some(moment) => moment.push(item),
                None => clicks.push(vec![vec![item]]),
            },
        }
    }
    let by_itself = items.first().is_some_and(|i| i.start != Start::Click);

    let mut t = Timeline { w, next: 2 };
    t.w.start("p:timing");
    t.w.start("p:tnLst");
    t.w.start("p:par");
    t.w.start("p:cTn")
        .attr("id", 1)
        .attr("dur", "indefinite")
        .attr("restart", "never")
        .attr("nodeType", "tmRoot");
    t.w.start("p:childTnLst");
    if clicks.is_empty() {
        // Only what is clicked on plays.
        t.next = 1;
    } else {
        t.w.start("p:seq")
            .attr("concurrent", 1)
            .attr("nextAc", "seek");
        t.w.start("p:cTn")
            .attr("id", 2)
            .attr("dur", "indefinite")
            .attr("nodeType", "mainSeq");
        t.w.start("p:childTnLst");
        for (c, click) in clicks.iter().enumerate() {
            let id = t.id();
            t.w.start("p:par");
            t.w.start("p:cTn").attr("id", id).attr("fill", "hold");
            t.w.start("p:stCondLst");
            t.w.start("p:cond").attr("delay", "indefinite").end();
            if c == 0 && by_itself {
                t.w.start("p:cond").attr("evt", "onBegin").attr("delay", 0);
                t.w.start("p:tn").attr("val", 2).end();
                t.w.end();
            }
            t.w.end();
            t.w.start("p:childTnLst");
            let mut at: u64 = 0;
            for moment in click {
                let id = t.id();
                t.w.start("p:par");
                t.w.start("p:cTn").attr("id", id).attr("fill", "hold");
                t.w.start("p:stCondLst");
                // A thousand effects of an hour each still fit the file's
                // 32 bits of thousandths of a second.
                t.w.start("p:cond")
                    .attr("delay", at.min(u64::from(u32::MAX)))
                    .end();
                t.w.end();
                t.w.start("p:childTnLst");
                for (n, item) in moment.iter().enumerate() {
                    let e = item.effect;
                    let (preset_id, class, subtype) = preset(e);
                    let id = t.id();
                    t.w.start("p:par");
                    t.w.start("p:cTn")
                        .attr("id", id)
                        .attr("presetID", preset_id)
                        .attr("presetClass", class)
                        .attr("presetSubtype", subtype);
                    if e.repeat > 1 {
                        t.w.attr("repeatCount", u64::from(e.repeat) * 1000);
                    }
                    if e.kind == EffectKind::Move {
                        t.w.attr("accel", 50_000).attr("decel", 50_000);
                    }
                    if e.reverse {
                        t.w.attr("autoRev", "1");
                    }
                    if e.kind != EffectKind::Transparency {
                        t.w.attr("fill", "hold");
                    }
                    if let Some(g) = item.group {
                        t.w.attr("grpId", g);
                    }
                    t.w.attr(
                        "nodeType",
                        match (n, item.start) {
                            (0, Start::Click) => "clickEffect",
                            (0, Start::After) => "afterEffect",
                            _ => "withEffect",
                        },
                    );
                    t.delay(e.delay);
                    t.w.start("p:childTnLst");
                    t.behaviours(item.target, e);
                    t.w.end();
                    t.w.end();
                    t.w.end();
                }
                t.w.end();
                t.w.end();
                t.w.end();
                at += moment.iter().map(|i| i.effect.length()).max().unwrap_or(0);
            }
            t.w.end();
            t.w.end();
            t.w.end();
        }
        t.w.end(); // p:childTnLst
        t.w.end(); // p:cTn
        for (list, evt) in [("p:prevCondLst", "onPrev"), ("p:nextCondLst", "onNext")] {
            t.w.start(list);
            t.w.start("p:cond").attr("evt", evt).attr("delay", 0);
            t.w.start("p:tgtEl");
            t.w.start("p:sldTgt").end();
            t.w.end();
            t.w.end();
            t.w.end();
        }
        t.w.end(); // p:seq
    }
    for (shape, play) in players {
        if play.video || !play.started {
            t.pressed(shape, play);
        }
        t.player(shape, play);
    }
    t.w.end(); // p:childTnLst
    t.w.end(); // p:cTn
    t.w.end(); // p:par
    t.w.end(); // p:tnLst
    if !builds.is_empty() {
        t.w.start("p:bldLst");
        for (shape, group, by_paragraph, back) in builds {
            t.w.start("p:bldP").attr("spid", shape).attr("grpId", group);
            if by_paragraph {
                t.w.attr("build", "p");
            }
            if back {
                t.w.attr("animBg", "1");
            }
            t.w.end();
        }
        t.w.end();
    }
    t.w.end();
}
