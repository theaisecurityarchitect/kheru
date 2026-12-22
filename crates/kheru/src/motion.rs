//! Movement: how a slide appears, and how what is on it comes, stands out,
//! moves and leaves.
//!
//! The author names an effect by a word. This module checks what was asked
//! for and writes the timeline of the slide. Every effect is written the way
//! PowerPoint writes it when the same effect is chosen there by hand, so
//! that the animation pane shows it under its own name and it can be
//! changed afterwards.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::drawing::{Fill, Line};
use kheru_ooxml::xml::XmlWriter;
use serde_json::{Value, json};

use crate::curve::{CurvePath, PathItem};
use crate::decode::{Cx, Decode, Defs, object, words};
use crate::layout::Builder;
use crate::scene::{PhKind, Shape, ShapeKind};
use crate::values::{OneOrMany, Paint};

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
    /// A sound that belongs to a transition, in detail.
    pub struct SoundParts {
        /// A WAV file.
        pub src: Option<String>,
        /// Plays again until the next sound.
        pub repeat: bool,
        /// Ends what is playing, instead of "src".
        pub stop: bool,
    }
}

/// A sound that belongs to a transition: the name of a file, or an object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundSpec(pub SoundParts);

impl Decode for SoundSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(src) => Some(Self(SoundParts {
                src: Some(src.clone()),
                ..SoundParts::default()
            })),
            other => {
                let p = SoundParts::decode(other, cx)?;
                if p.stop == p.src.is_some() {
                    cx.error("a sound has either a \"src\" or \"stop\": true", None);
                    return None;
                }
                Some(Self(p))
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = SoundParts::schema(defs);
        json!({
            "anyOf": [{ "type": "string" }, parts]
        })
    }
}

/// A sound that a transition or an effect starts, checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// The file, as an index into the scene's clips.
    pub clip: usize,
    /// What PowerPoint calls it.
    pub name: String,
}

/// What a transition does with sound.
#[derive(Debug, Clone, PartialEq)]
pub enum Ring {
    /// Starts one, which may play again and again.
    Start(Sound, bool),
    /// Stops what is playing.
    Stop,
}

/// The relationships of a slide to the sounds it starts, by clip.
pub type Sounds = std::collections::BTreeMap<usize, String>;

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
        /// A WAV file that is heard, or an object.
        pub sound: Option<SoundSpec>,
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
        /// It is uncovered in strips like those of a blind.
        Blinds = "blinds",
        /// It is uncovered in the squares of a chessboard.
        Checkerboard = "checkerboard",
        /// It is uncovered in lines here and there.
        RandomBars = "random_bars",
        /// It is uncovered in a rectangle.
        Box = "box",
        /// It is uncovered in a circle.
        Circle = "circle",
        /// It is uncovered in a diamond.
        Diamond = "diamond",
        /// It is uncovered in a cross.
        Plus = "plus",
        /// It is uncovered like a fan that opens to both sides.
        Wedge = "wedge",
        /// It is uncovered in steps from a corner.
        Strips = "strips",
        /// It slides out from behind its own edge.
        Peek = "peek",
        /// It is drawn out from its middle to its full width.
        Stretch = "stretch",
        /// It turns about its standing axis while it fades in.
        Swivel = "swivel",
        /// It grows and turns into its place.
        GrowTurn = "grow_turn",
        /// It rises from below the slide and settles.
        Rise = "rise",
        /// It falls in and bounces.
        Bounce = "bounce",
        /// It grows while it turns once around.
        Spinner = "spinner",
        /// It becomes wider while it fades in.
        Expand = "expand",
        /// It becomes narrower while it fades in.
        Compress = "compress",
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
        /// It takes another colour.
        FillColor = "fill_color",
        /// Its text takes another colour.
        TextColor = "text_color",
        /// Its line takes another colour.
        LineColor = "line_color",
        /// It takes another colour for a moment.
        ColorPulse = "color_pulse",
        /// Its colours become darker.
        Darken = "darken",
        /// Its colours become lighter.
        Lighten = "lighten",
        /// Its colours become greyer.
        Desaturate = "desaturate",
        /// Its colours change to those across the colour wheel.
        Complementary = "complementary",
        /// Its text becomes bold.
        Bold = "bold",
        /// Its text is underlined.
        Underline = "underline",
        /// A wave runs through it.
        Wave = "wave",
        /// It is seen for a moment.
        Flash = "flash",
        /// It comes along a spiral.
        Spiral = "spiral",
        /// It comes back like a boomerang.
        Boomerang = "boomerang",
        /// Letter by letter, each in two other colours first.
        ColorReveal = "color_reveal",
        /// It rises through the slide like the names after a film.
        Credits = "credits",
        /// It moves a little to the right while it is uncovered.
        Ease = "ease",
        /// It drifts down like a leaf.
        Drift = "drift",
        /// It shoots in and leans as it stops.
        LightSpeed = "light_speed",
        /// It grows while it turns twice around.
        Pinwheel = "pinwheel",
        /// Its letters fall and swing into place.
        Swish = "swish",
        /// A thin line comes and opens.
        ThinLine = "thin_line",
        /// Its letters come one after the other from the left.
        Unfold = "unfold",
        /// Its letters crack like a whip.
        Whip = "whip",
        /// It comes in a half circle from below.
        Revolve = "revolve",
        /// It is slung through the slide and stands up.
        Sling = "sling",
        /// It grows from below the middle and flies to its place.
        Zip = "zip",
        /// It comes along an arc and becomes smaller.
        Arc = "arc",
        /// It glides in and opens to its width.
        Glide = "glide",
        /// Its letters fall in and turn over.
        Flip = "flip",
        /// Its letters shimmer one after the other.
        Shimmer = "shimmer",
        /// It rises as a wide line and opens.
        Fold = "fold",
        /// It turns about its standing axis, without a fade.
        Twirl = "twirl",
        /// Its text is bold for a moment.
        BoldFlash = "bold_flash",
        /// It takes another colour with a blow.
        Blast = "blast",
        /// Another colour is brushed on letter by letter.
        BrushColor = "brush_color",
        /// It blends into another colour.
        ColorBlend = "color_blend",
        /// A wave of another colour runs through its letters.
        ColorWave = "color_wave",
        /// Its colours move a third of the circle back.
        HueBack = "hue_back",
        /// Its letters grow and take another colour.
        GrowWithColor = "grow_with_color",
        /// Its text becomes bold, slanted, underlined and takes another colour.
        StyleEmphasis = "style_emphasis",
        /// It grows upwards and takes another colour, and goes back.
        VerticalGrow = "vertical_grow",
        /// It comes slowly from an edge of the slide.
        CrawlIn = "crawl_in",
        /// Its colours move a third of the circle on.
        HueOn = "hue_on",
        /// Its text takes another font.
        Font = "font",
        /// Its text becomes larger or smaller.
        FontSize = "font_size",
        /// Its text becomes slanted.
        Italic = "italic",
        /// Its text becomes bold letter by letter.
        BoldReveal = "bold_reveal",
        /// It moves along a path.
        Move = "move",
        /// The film or sound plays.
        Play = "play",
        /// The film or sound pauses, or goes on.
        Pause = "pause",
        /// The film or sound stops.
        Stop = "stop",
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
        /// It is covered like by the hand of a clock.
        WheelOut = "wheel_out",
        /// It is covered in strips like those of a blind.
        BlindsOut = "blinds_out",
        /// It is covered in the squares of a chessboard.
        CheckerboardOut = "checkerboard_out",
        /// It is covered in lines here and there.
        RandomBarsOut = "random_bars_out",
        /// It is covered in a rectangle.
        BoxOut = "box_out",
        /// It is covered in a circle.
        CircleOut = "circle_out",
        /// It is covered in a diamond.
        DiamondOut = "diamond_out",
        /// It is covered in a cross.
        PlusOut = "plus_out",
        /// It is covered like by a fan.
        WedgeOut = "wedge_out",
        /// It is covered in steps from a corner.
        StripsOut = "strips_out",
        /// It slides away behind its own edge.
        PeekOut = "peek_out",
        /// It is pressed together to its middle.
        StretchOut = "stretch_out",
        /// It turns about its standing axis while it fades out.
        SwivelOut = "swivel_out",
        /// It shrinks and turns until it is gone.
        GrowTurnOut = "grow_turn_out",
        /// It rises a little and sinks below the slide.
        RiseOut = "rise_out",
        /// It bounces and falls away.
        BounceOut = "bounce_out",
        /// It shrinks while it turns once around.
        SpinnerOut = "spinner_out",
        /// It becomes narrower while it fades out.
        ExpandOut = "expand_out",
        /// It becomes wider while it fades out.
        CompressOut = "compress_out",
        /// It flashes once and is gone.
        FlashOut = "flash_out",
        /// It leaves along a spiral.
        SpiralOut = "spiral_out",
        /// It is thrown like a boomerang.
        BoomerangOut = "boomerang_out",
        /// Letter by letter, each in two other colours last.
        ColorRevealOut = "color_reveal_out",
        /// It sinks through the slide.
        CreditsOut = "credits_out",
        /// It moves a little to the left while it fades out.
        EaseOut = "ease_out",
        /// It is blown up and away like a leaf.
        DriftOut = "drift_out",
        /// It leans and shoots away.
        LightSpeedOut = "light_speed_out",
        /// It shrinks while it turns twice around.
        PinwheelOut = "pinwheel_out",
        /// Its letters tip over and fall.
        SwishOut = "swish_out",
        /// It closes to a thin line and leaves.
        ThinLineOut = "thin_line_out",
        /// Its letters leave one after the other to the left.
        UnfoldOut = "unfold_out",
        /// Its letters leave like the crack of a whip.
        WhipOut = "whip_out",
        /// It leaves in a half circle to below.
        RevolveOut = "revolve_out",
        /// It lies down and is slung away.
        SlingOut = "sling_out",
        /// It flies below the middle and shrinks.
        ZipOut = "zip_out",
        /// It leaves along an arc and becomes larger.
        ArcOut = "arc_out",
        /// It closes and glides away.
        GlideOut = "glide_out",
        /// Its letters turn over and fall away.
        FlipOut = "flip_out",
        /// It closes to a wide line and sinks.
        FoldOut = "fold_out",
        /// It turns about its standing axis until it is gone.
        TwirlOut = "twirl_out",
        /// It leaves slowly to an edge of the slide.
        CrawlOut = "crawl_out",
    }
}

impl EffectKind {
    /// The effect that lets the element come in the way this one lets it
    /// leave. Every other effect is its own.
    pub(crate) fn coming(self) -> Self {
        match self {
            Self::Disappear => Self::Appear,
            Self::FadeOut => Self::Fade,
            Self::FlyOut => Self::FlyIn,
            Self::FloatOut => Self::FloatIn,
            Self::WipeOut => Self::Wipe,
            Self::SplitOut => Self::Split,
            Self::ZoomOut => Self::Zoom,
            Self::DissolveOut => Self::Dissolve,
            Self::WheelOut => Self::Wheel,
            Self::BlindsOut => Self::Blinds,
            Self::CheckerboardOut => Self::Checkerboard,
            Self::RandomBarsOut => Self::RandomBars,
            Self::BoxOut => Self::Box,
            Self::CircleOut => Self::Circle,
            Self::DiamondOut => Self::Diamond,
            Self::PlusOut => Self::Plus,
            Self::WedgeOut => Self::Wedge,
            Self::StripsOut => Self::Strips,
            Self::PeekOut => Self::Peek,
            Self::StretchOut => Self::Stretch,
            Self::SwivelOut => Self::Swivel,
            Self::GrowTurnOut => Self::GrowTurn,
            Self::RiseOut => Self::Rise,
            Self::BounceOut => Self::Bounce,
            Self::SpinnerOut => Self::Spinner,
            Self::ExpandOut => Self::Expand,
            Self::CompressOut => Self::Compress,
            Self::CrawlOut => Self::CrawlIn,
            Self::FlashOut => Self::Flash,
            Self::SpiralOut => Self::Spiral,
            Self::BoomerangOut => Self::Boomerang,
            Self::ColorRevealOut => Self::ColorReveal,
            Self::CreditsOut => Self::Credits,
            Self::EaseOut => Self::Ease,
            Self::DriftOut => Self::Drift,
            Self::LightSpeedOut => Self::LightSpeed,
            Self::PinwheelOut => Self::Pinwheel,
            Self::SwishOut => Self::Swish,
            Self::ThinLineOut => Self::ThinLine,
            Self::UnfoldOut => Self::Unfold,
            Self::WhipOut => Self::Whip,
            Self::RevolveOut => Self::Revolve,
            Self::SlingOut => Self::Sling,
            Self::ZipOut => Self::Zip,
            Self::ArcOut => Self::Arc,
            Self::GlideOut => Self::Glide,
            Self::FlipOut => Self::Flip,
            Self::FoldOut => Self::Fold,
            Self::TwirlOut => Self::Twirl,
            other => other,
        }
    }

    /// Whether the element is not seen before the effect.
    pub(crate) fn enters(self) -> bool {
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
                | Self::Blinds
                | Self::Checkerboard
                | Self::RandomBars
                | Self::Box
                | Self::Circle
                | Self::Diamond
                | Self::Plus
                | Self::Wedge
                | Self::Strips
                | Self::Peek
                | Self::Stretch
                | Self::Swivel
                | Self::GrowTurn
                | Self::Rise
                | Self::Bounce
                | Self::Spinner
                | Self::Expand
                | Self::Compress
                | Self::CrawlIn
                | Self::Flash
                | Self::Spiral
                | Self::Boomerang
                | Self::ColorReveal
                | Self::Credits
                | Self::Ease
                | Self::Drift
                | Self::LightSpeed
                | Self::Pinwheel
                | Self::Swish
                | Self::ThinLine
                | Self::Unfold
                | Self::Whip
                | Self::Revolve
                | Self::Sling
                | Self::Zip
                | Self::Arc
                | Self::Glide
                | Self::Flip
                | Self::Fold
                | Self::Twirl
        )
    }

    /// Whether the element is not seen after the effect.
    pub(crate) fn leaves(self) -> bool {
        self.coming() != self
    }

    /// How long the effect takes when nothing is said, in thousandths of
    /// a second.
    fn usual(self) -> u32 {
        if let Some(r) = crate::rare::recipe(self) {
            return r.total;
        }
        match self.coming() {
            Self::CrawlIn => 5000,
            Self::FontSize => 2000,
            Self::Font | Self::Italic | Self::BoldReveal => 0,
            Self::Appear
            | Self::Transparency
            | Self::Bold
            | Self::Play
            | Self::Pause
            | Self::Stop => 0,
            Self::FloatIn
            | Self::Teeter
            | Self::GrowTurn
            | Self::Rise
            | Self::Expand
            | Self::Compress => 1000,
            Self::Wheel
            | Self::Wedge
            | Self::Box
            | Self::Circle
            | Self::Diamond
            | Self::Plus
            | Self::Swivel
            | Self::Bounce
            | Self::Grow
            | Self::Spin
            | Self::FillColor
            | Self::TextColor
            | Self::LineColor
            | Self::Move => 2000,
            _ => 500,
        }
    }

    /// Whether it tells a sound or a film what to do.
    pub(crate) fn commands(self) -> bool {
        matches!(self, Self::Play | Self::Pause | Self::Stop)
    }

    /// The colour the effect leads to when nothing is said; `None` for an
    /// effect that takes none.
    fn usual_color(self) -> Option<Color> {
        match self {
            Self::FillColor | Self::TextColor | Self::LineColor => {
                Some(Color::scheme(SchemeColor::Accent(2)))
            }
            Self::ColorPulse => Some(Color::scheme(SchemeColor::Bg1)),
            Self::ColorReveal
            | Self::ColorRevealOut
            | Self::Blast
            | Self::BrushColor
            | Self::ColorBlend
            | Self::ColorWave
            | Self::GrowWithColor
            | Self::StyleEmphasis
            | Self::VerticalGrow => Some(Color::scheme(SchemeColor::Accent(2))),
            _ => None,
        }
    }

    /// Whether the effect does something to this shape.
    pub(crate) fn suits(self, shape: &Shape) -> bool {
        let words = shape
            .text()
            .is_some_and(|t| t.paras.iter().any(|p| !blank(p)));
        match self {
            Self::TextColor
            | Self::Bold
            | Self::Underline
            | Self::Font
            | Self::FontSize
            | Self::Italic
            | Self::BoldReveal
            | Self::BoldFlash
            | Self::StyleEmphasis => words,
            Self::Play | Self::Pause | Self::Stop => shape.clip.is_some(),
            Self::FillColor => has_back(shape),
            Self::LineColor => {
                is_line(shape)
                    || matches!(&shape.kind, ShapeKind::Text(t)
                        if t.line.as_ref().is_some_and(|l| *l != Line::none()))
            }
            Self::ColorPulse
            | Self::Darken
            | Self::Lighten
            | Self::Desaturate
            | Self::Complementary
            | Self::HueOn
            | Self::HueBack => words || has_back(shape) || is_line(shape),
            _ => true,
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
        /// A chart one series after the other.
        Series = "series",
        /// A chart one category after the other.
        Category = "category",
        /// A chart one point after the other, series by series.
        SeriesPoint = "series_point",
        /// A chart one point after the other, category by category.
        CategoryPoint = "category_point",
    }
}

impl By {
    /// Whether this is a way for a chart to come.
    fn charts(self) -> bool {
        matches!(
            self,
            Self::Series | Self::Category | Self::SeriesPoint | Self::CategoryPoint
        )
    }
}

words! {
    /// In which pieces text is animated.
    pub enum Unit {
        /// All of it at once.
        Whole = "whole",
        /// One word after the other.
        Word = "word",
        /// One letter after the other.
        Letter = "letter",
    }
}

/// What becomes of an element once its effect is over and the next click
/// comes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Afterwards {
    /// It is gone.
    Hide,
    /// It takes another colour.
    Color(Color),
}

impl Decode for Afterwards {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if v.as_str().is_some_and(|s| s.trim() == "hide") {
            return Some(Self::Hide);
        }
        Paint::decode(v, cx).map(|p| Self::Color(p.0))
    }
    fn schema(defs: &mut Defs) -> Value {
        let paint = Paint::schema(defs);
        json!({ "anyOf": [{ "const": "hide" }, paint] })
    }
}

/// The way of a move.
#[derive(Debug, Clone, PartialEq)]
pub enum Way {
    /// A ready-made one, by its place in the list of them.
    Ready(&'static (&'static str, u32, &'static str)),
    /// One of its own.
    Own(CurvePath),
}

impl Decode for Way {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if let Some(name) = v.as_str().map(str::trim)
            && name.bytes().skip(1).any(|b| b.is_ascii_alphabetic())
            && !name.contains(char::is_whitespace)
            && !name.contains(',')
        {
            let Some(way) = crate::rare::way(&name.to_lowercase().replace('-', "_")) else {
                let names = crate::rare::WAYS.iter().map(|(n, _, _)| *n);
                let short: String = name.chars().take(60).collect();
                let hint = match crate::decode::closest(&short, names.clone()) {
                    Some(near) => format!("did you mean \"{near}\"?"),
                    None => format!("there are {}", names.collect::<Vec<_>>().join(", ")),
                };
                cx.error(format!("there is no way \"{short}\""), Some(hint));
                return None;
            };
            return Some(Self::Ready(way));
        }
        CurvePath::decode(v, cx).map(Self::Own)
    }
    fn schema(defs: &mut Defs) -> Value {
        let names: Vec<&str> = crate::rare::WAYS.iter().map(|(n, _, _)| *n).collect();
        json!({ "anyOf": [{ "enum": names }, CurvePath::schema(defs)] })
    }
}

object! {
    /// One effect, in detail.
    pub struct EffectParts {
        /// What happens. To come: "appear", "fade", "fly_in", "float_in",
        /// "wipe", "split", "zoom", "dissolve", "wheel" and more. To stand
        /// out: "grow", "spin", "pulse", "teeter", "transparency",
        /// "text_color" and more. To move: "move". To leave: "disappear",
        /// "fade_out", "fly_out" and the others that end in "_out".
        pub effect: EffectKind,
        /// The side the element comes from ("fly_in", "float_in", "peek"),
        /// or the side a "wipe" or "strips" starts at.
        pub from: Option<Edge>,
        /// The side the element leaves to ("fly_out", "float_out", "peek_out").
        pub to: Option<Edge>,
        /// Whether a "split", "blinds", a "checkerboard" or "random_bars"
        /// lie or stand.
        pub orientation: Option<Orientation>,
        /// Whether a "split", "box", "circle", "diamond" or "plus" runs from
        /// the middle ("out") or to it ("in").
        pub direction: Option<InOut>,
        /// How much: the factor of "grow" (1.5 by default), the degrees of
        /// "spin" (360 by default, less than zero turns the other way), or
        /// how see-through "transparency" makes the element, from 0 to 1.
        pub amount: Option<f64>,
        /// The way of a "move": an outline as a curve has it, in points,
        /// where [0, 0] is the place of the element; or the name of a
        /// ready-made one, such as "circle", which "amount" makes larger.
        pub path: Option<Way>,
        /// The font "font" leads to, such as "Georgia".
        pub font: Option<String>,
        /// The colour an effect such as "fill_color", "text_color" or
        /// "color_wave" leads to.
        pub color: Option<Paint>,
        /// When the effect starts: with a "click", "with" the effect before
        /// it, or "after" it.
        pub start: Start,
        /// The name of an element of the slide: the effect starts with a
        /// click on that element. Effects with the same "on" play one after
        /// the other, apart from the others of the slide.
        pub on: Option<String>,
        /// A bookmark of the film or sound "on" names: the effect starts
        /// when it is reached.
        pub bookmark: Option<String>,
        /// How long the effect waits before it starts, in seconds.
        pub delay: Seconds,
        /// How long the effect takes, in seconds.
        pub duration: Option<Seconds>,
        /// How often the effect plays.
        pub repeat: Times = Times(1),
        /// Whether the effect runs back to where it began each time.
        pub reverse: bool,
        /// In how many steps: "whole", "paragraph" or "item"; a chart also
        /// by "series", "category", "series_point" or "category_point".
        pub by: Option<By>,
        /// Whether the axes and the legend of a chart that comes step by
        /// step come first, with a step of their own. With false they are
        /// there from the start.
        pub axes: Option<bool>,
        /// The pieces text comes in: "whole", "word" or "letter".
        pub text: Option<Unit>,
        /// The time between two words or letters, in seconds. By default a
        /// tenth of the duration.
        pub gap: Option<Seconds>,
        /// What becomes of the element with the click after the effect:
        /// "hide", or the colour it takes.
        pub afterwards: Option<Afterwards>,
        /// A WAV file that is heard with it.
        pub sound: Option<String>,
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
    /// What is to be heard.
    pub sound: Option<Ring>,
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
    /// The colour it leads to, for an effect that takes one.
    pub color: Option<Color>,
    /// The way of a move, in the notation of the file.
    pub path: String,
    /// The font a text takes.
    pub font: Option<String>,
    /// The number PowerPoint knows a ready-made way by.
    pub way: u32,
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
    /// How a chart comes step by step, and whether its axes are a step.
    pub chart: Option<(By, bool)>,
    /// The pieces text comes in.
    pub unit: Unit,
    /// The time between two pieces in thousandths of a second; `None` for
    /// a tenth of the duration.
    pub gap: Option<u32>,
    /// What becomes of the shape with the next click.
    pub afterwards: Option<Afterwards>,
    /// A sound that starts with it.
    pub sound: Option<Sound>,
    /// The name of the element a click on which starts the effect, and the
    /// place it was written at.
    pub on: Option<Box<(String, String)>>,
    /// The place the effect was written at.
    pub at: String,
    /// The mark of that element, once it is found.
    pub trigger: Option<u32>,
    /// The bookmark of that element it starts at, instead of a click.
    pub bookmark: Option<String>,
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
            color: None,
            path: String::new(),
            font: None,
            way: 0,
            start: Start::Click,
            delay: 0,
            duration: 0,
            repeat: 1,
            reverse: false,
            paragraphs: false,
            chart: None,
            unit: Unit::Whole,
            gap: None,
            afterwards: None,
            sound: None,
            on: None,
            at: String::new(),
            trigger: None,
            bookmark: None,
            order: 0,
            seq: 0,
        }
    }

    /// The time between two words or letters, in thousandths of a second.
    fn pause(&self) -> u64 {
        let share = crate::rare::recipe(self.kind).map_or(0, |r| r.gap);
        let share = if share == 0 { 10_000 } else { share };
        let usual = u64::from(self.duration) * u64::from(share) / 100_000;
        self.gap.map_or(usual, u64::from)
    }

    /// How long the effect keeps the slide busy when it plays on this part
    /// of the shape.
    pub(crate) fn length(&self, shape: &Shape, part: Part) -> u64 {
        let once = u64::from(self.duration) * if self.reverse { 2 } else { 1 };
        let pieces = pieces(shape, part, self.unit).saturating_sub(1) as u64;
        u64::from(self.delay) + once * u64::from(self.repeat) + pieces * self.pause()
    }
}

fn millis(seconds: f64) -> u32 {
    (seconds * 1000.0).round() as u32
}

/// A number of the path of a move: a share of the slide.
pub(crate) fn share(n: f64) -> String {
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
        crate::text::RunKind::SlideNumber
        | crate::text::RunKind::Date(_)
        | crate::text::RunKind::Math(_)
        | crate::text::RunKind::Icon(_) => false,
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
        let sound = match &t.sound {
            None => None,
            Some(SoundSpec(SoundParts { src: None, .. })) => Some(Ring::Stop),
            Some(SoundSpec(SoundParts {
                src: Some(src),
                repeat,
                ..
            })) => {
                let sound = self.short_sound(src, &format!("{path}/sound"))?;
                Some(Ring::Start(sound, *repeat))
            }
        };
        // A slide that moves on by itself needs no effect for it.
        if t.kind == K::None && after.is_none() && t.click && sound.is_none() {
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
            sound,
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
            K::FlyIn | K::CrawlIn | K::Peek => ("from", "to", &Edge::ALL, Edge::Bottom),
            K::FloatIn => ("from", "to", &[Edge::Top, Edge::Bottom], Edge::Bottom),
            K::Wipe | K::WipeOut => ("from", "to", &Edge::ALL, Edge::Left),
            K::FlyOut | K::CrawlOut | K::PeekOut => ("to", "from", &Edge::ALL, Edge::Bottom),
            K::Strips | K::StripsOut => ("from", "to", &[Edge::Left, Edge::Right], Edge::Right),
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
                format!(
                    "\"{word}\" knows only \"{}\" and \"{}\"",
                    sides[0].as_str(),
                    sides[1].as_str()
                ),
                None,
            );
            sound = false;
        }
        let split = kind.coming() == K::Split;
        let lies = matches!(kind.coming(), K::Blinds | K::Checkerboard | K::RandomBars);
        let opens = matches!(kind.coming(), K::Box | K::Circle | K::Diamond | K::Plus);
        for (name, given, used) in [
            ("orientation", e.orientation.is_some(), split || lies),
            ("direction", e.direction.is_some(), split || opens),
            ("color", e.color.is_some(), kind.usual_color().is_some()),
            (
                "afterwards",
                e.afterwards.is_some(),
                !kind.leaves() && !kind.commands(),
            ),
            (
                "text",
                e.text.is_some_and(|u| u != Unit::Whole),
                !kind.commands(),
            ),
        ] {
            if given && !used {
                self.warn(
                    &format!("{path}/{name}"),
                    format!("\"{name}\" is not used by \"{word}\""),
                    None,
                );
            }
        }

        if e.bookmark.is_some() && e.on.is_none() {
            self.error(
                &format!("{path}/bookmark"),
                "nothing says of which film or sound this is a bookmark",
                Some("add \"on\" with the \"name\" of the film"),
            );
            sound = false;
        }

        // How much.
        let amount = match (kind, e.amount) {
            (K::Move, a) if matches!(e.path, Some(Way::Ready(_))) => {
                let a = a.unwrap_or(1.0);
                if !(0.05..=8.0).contains(&a) {
                    self.error(
                        &format!("{path}/amount"),
                        "a ready-made way takes a factor from 0.05 to 8",
                        Some("2 makes the way twice as large"),
                    );
                    sound = false;
                }
                a
            }
            (K::Grow | K::FontSize, a) => {
                let a = a.unwrap_or(1.5);
                if !(0.05..=20.0).contains(&a) {
                    self.error(
                        &format!("{path}/amount"),
                        format!("\"{word}\" takes a factor from 0.05 to 20"),
                        Some("1.5 makes it half as large again"),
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
            (K::Move, Some(Way::Ready((_, _, ready)))) => {
                way = match amount {
                    1.0 => (*ready).to_owned(),
                    by => {
                        let larger =
                            |n: &str| n.parse().map_or(n.to_owned(), |v: f64| share(v * by));
                        ready.split(' ').map(larger).collect::<Vec<_>>().join(" ")
                    }
                };
            }
            (K::Move, Some(Way::Own(p))) => match self.way(p, &format!("{path}/path")) {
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
        // The font, or what PowerPoint knows a ready-made way by.
        let mut font = None;
        match (kind, &e.font) {
            (K::Font, Some(f)) => {
                let f = f.trim();
                if f.is_empty() || f.chars().count() > 100 || f.chars().any(char::is_control) {
                    self.error(
                        &format!("{path}/font"),
                        "this is no name of a font",
                        Some("for example \"Georgia\""),
                    );
                    sound = false;
                }
                font = Some(f.to_owned());
            }
            (K::Font, None) => {
                self.error(
                    path,
                    "\"font\" needs the name of one",
                    Some("add \"font\": \"Georgia\""),
                );
                sound = false;
            }
            (_, Some(_)) => self.warn(
                &format!("{path}/font"),
                format!("\"font\" is not used by \"{word}\""),
                Some("the effect that changes the font is \"font\""),
            ),
            (_, None) => {}
        }
        // Text in pieces.
        let unit = match (kind, e.text) {
            (K::Play | K::Pause | K::Stop, _) => Unit::Whole,
            (_, Some(unit)) => unit,
            (K::Wave | K::Underline | K::BoldReveal, None) => Unit::Letter,
            (k, None) if crate::rare::recipe(k).is_some_and(|r| r.gap > 0) => Unit::Letter,
            _ => Unit::Whole,
        };
        let mut gap = None;
        if e.gap.is_some() {
            match self.seconds(e.gap, 0.0, &format!("{path}/gap")) {
                Some(_) if unit == Unit::Whole => self.warn(
                    &format!("{path}/gap"),
                    "\"gap\" is the time between words or letters; the text comes as a whole",
                    Some("add \"text\": \"word\" or \"letter\""),
                ),
                Some(g) => gap = Some(g),
                None => sound = false,
            }
        }
        // Without a duration there is no tenth of it.
        if unit != Unit::Whole && gap.is_none() && duration == 0 {
            gap = Some(if kind == K::BoldReveal { 25 } else { 50 });
        }
        if e.axes.is_some() && !e.by.is_some_and(By::charts) {
            self.warn(
                &format!("{path}/axes"),
                "\"axes\" is only used by a chart that comes step by step",
                Some("add \"by\": \"series\" or \"category\""),
            );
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
                vertical: e.orientation.map_or(split, |o| o == Orientation::Vertical),
                inward: e.direction.map_or(opens, |d| d == InOut::In),
                color: kind
                    .usual_color()
                    .map(|usual| self.full(e.color.map_or(usual, |p| p.0))),
                amount,
                path: way,
                font,
                way: match &e.path {
                    Some(Way::Ready((_, id, _))) => *id,
                    _ => 0,
                },
                start: e.start,
                delay,
                duration,
                repeat,
                reverse,
                paragraphs: false,
                chart: None,
                unit,
                gap,
                afterwards: e
                    .afterwards
                    .filter(|_| !kind.leaves() && !kind.commands())
                    .map(|a| match a {
                        Afterwards::Color(c) => Afterwards::Color(self.full(c)),
                        Afterwards::Hide => Afterwards::Hide,
                    }),
                sound: e
                    .sound
                    .as_ref()
                    .and_then(|s| self.short_sound(s, &format!("{path}/sound"))),
                on: e
                    .on
                    .as_ref()
                    .map(|n| Box::new((n.trim().to_owned(), format!("{path}/on")))),
                at: path.to_owned(),
                trigger: None,
                bookmark: e.bookmark.as_ref().map(|b| b.trim().to_owned()),
                order: e.order,
                seq: 0,
            },
            e.by,
        ))
    }

    /// An effect knows no see-through colours: PowerPoint shows them in
    /// full. They become what they look like on the background.
    fn full(&self, color: Color) -> Color {
        if color.alpha.is_some_and(|a| a < 100_000) {
            self.over_background(color)
        } else {
            color
        }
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
            let axes = spec.0.axes.unwrap_or(true);
            if effect.kind.commands() && !which.iter().any(|&k| shapes[k].clip.is_some()) {
                if !which.is_empty() {
                    self.error(
                        &at,
                        format!(
                            "\"{}\" is for a film or a sound, and this is none",
                            effect.kind.as_str()
                        ),
                        None,
                    );
                }
                continue;
            }
            if !which.is_empty() {
                let some = |f: &dyn Fn(&Shape) -> bool| which.iter().any(|&k| f(&shapes[k]));
                let word = effect.kind.as_str();
                let said = if !some(&|s| effect.kind.suits(s)) {
                    Some((
                        "effect",
                        format!("the element has nothing \"{word}\" could change"),
                    ))
                } else if effect.unit != Unit::Whole && !some(&|s| has_words(s)) {
                    spec.0.text.map(|_| {
                        (
                            "text",
                            "the element has no text of its own that could come in pieces"
                                .to_owned(),
                        )
                    })
                } else if by.charts() && !some(&|s| chart_steps(s, by, false).len() > 1) {
                    Some((
                        "by",
                        if some(&|s| matches!(s.kind, ShapeKind::Chart(..))) {
                            format!(
                                "the chart has only one step by \"{}\"; it comes as a whole",
                                by.as_str()
                            )
                        } else {
                            format!("only a chart comes by \"{}\"", by.as_str())
                        },
                    ))
                } else {
                    None
                };
                if let Some((key, message)) = said {
                    let at = match spec.0
                        == (EffectParts {
                            effect: spec.0.effect,
                            ..Default::default()
                        }) {
                        true => at.clone(),
                        false => format!("{at}/{key}"),
                    };
                    self.warn(&at, message, None);
                }
            }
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
                    e.chart = stepwise(&shapes[k], by, axes);
                    if e.kind.commands() {
                        // What stands beside the clip, such as its caption,
                        // has nothing to do.
                        if shapes[k].clip.is_none() {
                            continue;
                        }
                        if e.kind == EffectKind::Play {
                            e.play = true;
                            e.duration = plays_for(&shapes[k]);
                        }
                    }
                    if n > 0 {
                        // Several shapes at the same moment are heard once.
                        e.sound = None;
                    }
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
                && s.rides.is_none()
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
        if let Some(on) = &effect.on {
            self.error(
                &on.1,
                "a slide is built up by clicks on the slide, not on an element",
                Some("give \"animate\" with \"on\" to the elements themselves"),
            );
            return;
        }
        let by = by.unwrap_or(By::Paragraph);
        let axes = spec.0.axes.unwrap_or(true);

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
                for e in &mut shapes[i].effects {
                    // What a click on an element starts comes in no order.
                    played |= e.on.is_none();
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
            e.paragraphs = !matches!(by, By::Whole | By::Item) && has_paragraphs(&shapes[i]);
            e.chart = stepwise(&shapes[i], by, axes);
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
        // Icons in a text do the same once more.
        let riders = |i: usize| {
            let after = shapes[i + 1..].iter();
            after.take_while(|s| s.rides.is_some()).count()
        };
        let count: usize = shapes
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.effects.is_empty())
            .map(|(i, s)| {
                let own: usize = s.effects.iter().map(|e| cost(s, e)).sum();
                let lent: usize = s.effects.iter().map(|e| 1 + e.path.len() / 500).sum();
                own + riders(i) * lent
            })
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
        // The words that come one after the other take their time.
        let mut told: std::collections::BTreeSet<&str> = Default::default();
        for shape in shapes.iter() {
            for e in shape.effects.iter().filter(|e| e.unit != Unit::Whole) {
                let long = parts(shape, e)
                    .iter()
                    .any(|(part, _)| e.length(shape, *part) > millis(MAX_SECONDS).into());
                if long && told.insert(&e.at) {
                    let key = if e.gap.is_some() { "/gap" } else { "" };
                    self.error(
                        &format!("{}{key}", e.at),
                        "an effect takes at most an hour, with the time between words or letters",
                        Some("make \"gap\" shorter"),
                    );
                }
            }
        }
        self.look_at_triggers(shapes);
        // Something that leaves before it came, or comes when it is
        // already there, is most often a slip.
        for shape in shapes.iter() {
            // What clicks on elements do has no order.
            if shape.effects.iter().any(|e| e.on.is_some()) {
                continue;
            }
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

    /// Finds the elements a click on which starts an effect. `composed` are
    /// the names of elements made of several shapes.
    pub(crate) fn find_triggers(&mut self, shapes: &mut [Shape], composed: &[String]) {
        let mut wanted: Vec<(usize, usize)> = Vec::new();
        for (i, s) in shapes.iter().enumerate() {
            wanted.extend((0..s.effects.len()).filter_map(|k| {
                s.effects[k].on.as_ref()?;
                Some((i, k))
            }));
        }
        if wanted.is_empty() {
            return;
        }
        // The first one of a name counts, as for lines.
        let mut names: std::collections::BTreeMap<String, usize> = Default::default();
        for (i, s) in shapes.iter().enumerate() {
            if s.named && !s.unseen {
                names.entry(s.name.clone()).or_insert(i);
            }
        }
        // One effect may lie on many shapes; what is wrong is said once.
        let mut told: std::collections::BTreeSet<String> = Default::default();
        for (i, k) in wanted {
            let Some((name, at)) = shapes[i].effects[k].on.as_deref().cloned() else {
                continue;
            };
            let wrong: Option<(String, Option<String>)> = match names.get(&name) {
                None => {
                    let near = crate::decode::closest(
                        &name,
                        names
                            .keys()
                            .map(String::as_str)
                            .filter(|n| n.len() <= 60)
                            .take(200),
                    )
                    .filter(|_| name.len() <= 60);
                    Some((
                        format!("no element that lies on the slide itself is named \"{name}\""),
                        Some(near.map_or_else(
                            || "give the element a \"name\" and use it here".to_owned(),
                            |n| format!("did you mean \"{n}\"?"),
                        )),
                    ))
                }
                Some(_) if composed.contains(&name) => Some((
                    format!(
                        "\"{name}\" is made of several shapes; a click starts an effect only on a single one"
                    ),
                    Some("put it into a group, and give the group the name".to_owned()),
                )),
                Some(&n) if at_bookmark(&shapes[n], &shapes[i].effects[k]).is_some() => {
                    at_bookmark(&shapes[n], &shapes[i].effects[k])
                }
                Some(&n) => {
                    if shapes[n].link.is_some() && told.insert(at.clone()) {
                        self.warn(
                            &at,
                            format!("\"{name}\" is a link; a click follows it"),
                            Some("start the effect from an element without a link"),
                        );
                    }
                    let mark = *shapes[n].mark.get_or_insert_with(|| {
                        self.last_mark += 1;
                        self.last_mark
                    });
                    shapes[i].effects[k].trigger = Some(mark);
                    None
                }
            };
            if let Some((message, hint)) = wrong
                && told.insert(at.clone())
            {
                self.error(&at, message, hint.as_deref());
            }
        }
    }

    /// An element that waits for a click on one that is not there, such as
    /// itself, never comes.
    fn look_at_triggers(&mut self, shapes: &[Shape]) {
        // Whole elements that are not there at the start: what lets each
        // come, and where that was written.
        let comes = |s: &Shape| -> Vec<Effect> {
            let seen = s
                .effects
                .iter()
                .any(|e| !e.play && (e.kind.leaves() || e.paragraphs || e.chart.is_some()));
            let enters = s.effects.iter().filter(|e| !e.play && e.kind.enters());
            if seen {
                Vec::new()
            } else {
                enters.cloned().collect()
            }
        };
        if shapes
            .iter()
            .all(|s| s.effects.iter().all(|e| e.trigger.is_none()))
        {
            return;
        }
        let mut waiting: Vec<(&Shape, Vec<Effect>)> = shapes
            .iter()
            .map(|s| (s, comes(s)))
            .filter(|(_, e)| !e.is_empty())
            .collect();
        // One after the other is found to come, until nothing changes.
        loop {
            let absent: std::collections::BTreeSet<u32> =
                waiting.iter().filter_map(|(s, _)| s.mark).collect();
            let before = waiting.len();
            waiting.retain(|(_, effects)| {
                effects
                    .iter()
                    .all(|e| e.trigger.is_some_and(|t| absent.contains(&t)))
            });
            if waiting.len() == before {
                break;
            }
        }
        let mut told: std::collections::BTreeSet<String> = Default::default();
        for (_, effects) in &waiting {
            if let Some((name, at)) = effects[0].on.as_deref()
                && told.insert(at.clone())
            {
                self.warn(
                    at,
                    format!(
                        "the element never comes: it waits for a click on \"{name}\", which is not there before"
                    ),
                    Some("start it by a click on an element that is there from the beginning"),
                );
            }
        }
    }

    /// Nothing waits for a clip whose end is not known.
    fn look_at_clips(&mut self, shapes: &[Shape]) {
        let mut played: Vec<(&Effect, &Shape)> = shapes
            .iter()
            .flat_map(|s| s.effects.iter().map(move |e| (e, s)))
            .filter(|(e, _)| e.on.is_none())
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
            .filter(|(e, _)| !e.play && e.on.is_none())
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

/// What is wrong with an effect that a click on a shape, or a bookmark of
/// it, is to start, and what helps.
fn at_bookmark(clip: &Shape, e: &Effect) -> Option<(String, Option<String>)> {
    let short = |s: &str| s.chars().take(60).collect::<String>();
    let name = short(&clip.name);
    match (&clip.clip, &e.bookmark) {
        (None, None) => None,
        (Some(_), None) => Some((
            format!("a click on \"{name}\" plays it, and starts no effect"),
            Some("add a \"bookmark\" of it to start the effect while it plays".to_owned()),
        )),
        (None, Some(_)) => Some((
            format!("\"{name}\" is no film or sound, and has no bookmarks"),
            None,
        )),
        (Some(all), Some(b)) if !all.iter().any(|(n, _)| n == b) => {
            let known: Vec<String> = all.iter().take(12).map(|(n, _)| short(n)).collect();
            Some((
                format!("\"{name}\" has no bookmark \"{}\"", short(b)),
                Some(if known.is_empty() {
                    "give it \"bookmarks\": [{\"name\": \"hall\", \"at\": 12}]".to_owned()
                } else {
                    format!("its bookmarks: {}", known.join(", "))
                }),
            ))
        }
        _ => None,
    }
}

/// How long a clip plays once the slide starts it; nothing if that is not
/// known, or if it goes on over other slides.
pub(crate) fn plays_for(shape: &Shape) -> u32 {
    shape
        .play()
        .filter(|p| !p.looped && p.slides == 1)
        .and_then(|p| p.millis)
        .unwrap_or(0)
}

/// Whether nobody has said yet how the shape comes.
fn untouched(s: &Shape) -> bool {
    s.effects.iter().all(|e| e.play || e.kind.commands())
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
pub(crate) fn follow(start: Start, first_step: bool, first_of_step: bool) -> Start {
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

/// Whether the shape has text of its own that can come in pieces.
fn has_words(s: &Shape) -> bool {
    s.text().is_some_and(|t| t.paras.iter().any(|p| !blank(p)))
}

/// The part of a shape an effect acts on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Part {
    /// The whole shape.
    All,
    /// The shape without its text.
    Back,
    /// One paragraph.
    Para(u32),
    /// The axes, the legend and the title of a chart.
    Axes,
    /// One series of a chart.
    Series(u32),
    /// One category of a chart.
    Category(u32),
    /// One point of a chart: its series and its category.
    Point(u32, u32),
}

/// How many words or letters lie in this part of the shape. Spaces do not
/// count, as PowerPoint has it.
pub(crate) fn pieces(shape: &Shape, part: Part, unit: Unit) -> usize {
    use crate::text::RunKind;
    let Some(text) = shape.text().filter(|_| unit != Unit::Whole) else {
        return 1;
    };
    let count = |p: &crate::text::Para| {
        let mut whole = String::new();
        for r in &p.runs {
            match r.kind {
                RunKind::Text => whole.push_str(&r.text),
                RunKind::Break => whole.push(' '),
                RunKind::SlideNumber | RunKind::Date(_) | RunKind::Math(_) => whole.push('0'),
                // A space that ends no word.
                RunKind::Icon(_) => {}
            }
        }
        match unit {
            Unit::Letter => whole.chars().filter(|c| !c.is_whitespace()).count(),
            _ => whole.split_whitespace().count(),
        }
    };
    match part {
        Part::All => text.paras.iter().map(count).sum(),
        Part::Para(i) => text.paras.get(i as usize).map_or(1, count),
        _ => 1,
    }
}

/// How the shape comes when it is a chart and is to come step by step.
fn stepwise(shape: &Shape, by: By, axes: bool) -> Option<(By, bool)> {
    let ShapeKind::Chart(chart, _) = &shape.kind else {
        return None;
    };
    (by.charts() && chart_steps(shape, by, false).len() > 1).then(|| (chart_by(chart, by), axes))
}

/// The bars of a waterfall or a funnel are made of several series that mean
/// nothing by themselves: they come category by category.
fn chart_by(chart: &kheru_ooxml::chart::Chart, by: By) -> By {
    if by.charts() && !chart.source.is_empty() {
        By::Category
    } else {
        by
    }
}

/// The steps a chart comes in.
fn chart_steps(shape: &Shape, by: By, axes: bool) -> Vec<Part> {
    let ShapeKind::Chart(chart, _) = &shape.kind else {
        return Vec::new();
    };
    let count: usize = chart.plots.iter().map(|p| p.series.len()).sum();
    let points = chart
        .plots
        .iter()
        .flat_map(|p| &p.series)
        .map(|s| s.values.len())
        .chain([chart.categories.len()])
        .max()
        .unwrap_or(0);
    let (series, points) = (0..count as u32, 0..points as u32);
    let mut out = Vec::new();
    if axes {
        out.push(Part::Axes);
    }
    let by = chart_by(chart, by);
    match by {
        By::Series => out.extend(series.map(Part::Series)),
        By::Category => out.extend(points.map(Part::Category)),
        By::SeriesPoint => {
            out.extend(series.flat_map(|s| points.clone().map(move |p| Part::Point(s, p))));
        }
        By::CategoryPoint => {
            out.extend(points.flat_map(|p| series.clone().map(move |s| Part::Point(s, p))));
        }
        By::Whole | By::Paragraph | By::Item => {}
    }
    out
}

/// What an effect acts on one after the other, each with how deep it lies
/// below the first paragraph of its list item.
pub(crate) fn parts(shape: &Shape, effect: &Effect) -> Vec<(Part, u8)> {
    if let Some((by, axes)) = effect.chart {
        return chart_steps(shape, by, axes)
            .into_iter()
            .map(|p| (p, 0))
            .collect();
    }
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

/// The sounds a slide starts, as indexes into the clips.
pub(crate) fn heard(shift: Option<&Shift>, shapes: &[Shape]) -> std::collections::BTreeSet<usize> {
    let own = shift.and_then(|s| match &s.sound {
        Some(Ring::Start(sound, _)) => Some(sound.clip),
        _ => None,
    });
    let effects = shapes.iter().flat_map(|s| &s.effects);
    own.into_iter()
        .chain(effects.filter_map(|e| Some(e.sound.as_ref()?.clip)))
        .collect()
}

/// Writes how a slide appears.
pub fn write_transition(w: &mut XmlWriter, t: &Shift, sounds: &Sounds) {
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
    let ring = |w: &mut XmlWriter| match &t.sound {
        Some(Ring::Start(sound, again)) => {
            let Some(rel) = sounds.get(&sound.clip) else {
                return;
            };
            w.start("p:sndAc").start("p:stSnd");
            if *again {
                w.attr("loop", 1);
            }
            w.start("p:snd")
                .attr("r:embed", rel)
                .attr("name", &sound.name)
                .end();
            w.end().end();
        }
        Some(Ring::Stop) => {
            w.start("p:sndAc").start("p:endSnd").end().end();
        }
        None => {}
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
        ring(w);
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
    ring(w);
    w.end(); // p:transition
    w.end(); // mc:Choice
    w.start("mc:Fallback");
    head(w, false);
    classic(w);
    ring(w);
    w.end();
    w.end();
    w.end();
}
