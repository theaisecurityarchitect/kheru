//! Lays slides out: decides which layout a slide uses, turns its text into
//! styled runs, and gives every element a place.

use std::collections::BTreeMap;

use kheru_ooxml::color::{Color, SchemeColor, contrast, luminance};
use kheru_ooxml::drawing::{Effects, Fill, Geometry, Gradient, GradientKind, Line};
use kheru_ooxml::handles::{self, Handle};
use kheru_ooxml::units::{Emu, angle};

use crate::decode::Problem;
use crate::design::{Design, LayoutDef, PhDef};
use crate::model::{
    Adjust, Align, Block, Case, Comment, Content, Dir, Document, Fit, Icon, Inline, Layout, Mask,
    Place, ShapeEl, Slide, Span, TextBox, TextStyle, VAlign,
};
use crate::scene::{
    self, Media, Ph, PhKind, Rect, Remark, SceneSlide, Shape, ShapeKind, TextShape,
};
use crate::text::{
    CharStyle, FontRef, Fonts, LevelStyle, LinkTarget, Marker, Para, ParaStyle, Run, RunKind, Text,
    measure,
};
use crate::values::{FillSpec, Finish, GlowSpec, StrokeSpec, reflection_of, shadow_of};
use crate::{Assets, Limits};

/// The smallest factor text is shrunk by to make it fit.
pub const MIN_SCALE: f64 = 0.6;

/// Builds the scene of a presentation.
pub struct Builder<'a> {
    /// The design in use: that of the slide being laid out.
    pub design: &'a Design,
    /// The design of the presentation, with those of all slide masters.
    main: &'a Design,
    /// The slide master of the slide being laid out, by its number.
    pub(crate) master: usize,
    /// The slide master of slides that name none.
    usual: usize,
    /// The fonts of the theme.
    pub fonts: Fonts,
    /// The files handed over by the caller.
    pub assets: &'a Assets,
    /// The limits in force.
    pub limits: &'a Limits,
    /// Pictures used so far.
    pub media: Vec<Media>,
    /// Sounds and films used so far.
    pub clips: Vec<crate::media::Clip>,
    /// The values that were filled into the document, if it asked for data:
    /// the placeholders of a file that is changed are filled from them.
    pub values: Option<medu_template::Filler>,
    pub(crate) media_index: BTreeMap<String, usize>,
    /// The same for sounds and films, and for the pictures Kheru draws. They
    /// are kept apart, as a document may name anything.
    pub(crate) clip_index: BTreeMap<String, usize>,
    pub(crate) drawn_index: BTreeMap<String, usize>,
    /// The SVG pictures that were looked at for what PowerPoint leaves out.
    pub(crate) svg_told: std::collections::BTreeSet<(usize, bool)>,
    /// The bitmaps of SVG pictures, if they could be drawn, and what is to
    /// be told about them.
    pub(crate) bitmaps: BTreeMap<usize, (Option<usize>, Option<String>)>,
    /// The pictures that were looked for, in the order of the first try,
    /// so that a trial can forget what it tried.
    pub(crate) tried: Vec<(bool, String)>,
    pub(crate) media_bytes: u64,
    /// Things that are wrong: no file is written.
    pub errors: Vec<Problem>,
    /// Things worth a look: the file is written anyway.
    pub warnings: Vec<Problem>,
    /// What happens to text that does not fit.
    pub fit: Fit,
    /// The language of the presentation.
    pub lang: Option<String>,
    /// The number of slides, to check links between them.
    pub slide_count: usize,
    /// Who signs a comment that names nobody, and when: the first author
    /// and the date of the presentation.
    pub(crate) signer: Option<String>,
    pub(crate) signed: Option<String>,
    pub(crate) comments: usize,
    /// Whether comments are written in the form PowerPoint writes since
    /// 2021: that can say that a matter is settled.
    pub newer_comments: bool,
    pub(crate) groups: usize,
    /// Lines that wait for the elements they join, and how deep in groups
    /// the element being laid out lies.
    pub(crate) pending: Vec<crate::draw::Pending>,
    pub(crate) group_depth: usize,
    /// How slides appear that do not say it for themselves.
    pub(crate) transition: Option<crate::motion::Shift>,
    /// Counts the effects that were asked for, so that they play in that order.
    pub(crate) effect_seq: u32,
    /// The effects of all slides so far.
    pub(crate) effects: usize,
    pub(crate) elements: usize,
    pub(crate) paragraphs: usize,
    pub(crate) run_count: usize,
    pub(crate) chart_points: usize,
    /// The pieces of all outlines so far.
    pub(crate) outline_pieces: usize,
    /// The shapes diagrams have on the slide being laid out.
    pub(crate) drawn_shapes: usize,
    /// The nodes of all diagrams so far.
    pub(crate) diagram_nodes: u32,
    /// Diagrams that are drawn, by their source, the colour of text and the
    /// slide master.
    pub(crate) diagrams: BTreeMap<(String, [u8; 3], usize), std::sync::Arc<iteru::Scene>>,
    /// On the slide being laid out: the names that stand for an element of
    /// several shapes, of which only the first carries the name.
    pub(crate) composed: Vec<String>,
    /// Whether an icon in a line of text can be laid over its gap: only
    /// where Kheru knows the place of the text.
    icons_in_text: bool,
    /// The number the last shape got that a line is attached to.
    pub(crate) last_mark: u32,
    /// The icons of the document: name, outline, and whether it is filled.
    pub(crate) own_icons: Vec<(String, Vec<crate::curve::PathItem>, bool)>,
    /// What is left of the work on outlines that cross themselves.
    pub(crate) winding: usize,
    /// How much code was measured.
    pub(crate) code_bytes: usize,
    /// Problems that found no room in the lists.
    dropped: usize,
    /// Set when a limit over the whole presentation is reached: the work
    /// stops there.
    stopped: bool,
    /// When the work has to be done, if there is a limit.
    pub deadline: Option<std::time::Instant>,
    /// The slide being laid out, counted from zero.
    pub(crate) current: usize,
    /// The colour the slide being laid out gave itself, if it did.
    pub(crate) ground: Option<kheru_ooxml::color::Rgb>,
    /// Where the next slide stands in the JSON, if not under "slides".
    pub(crate) slide_path: Option<String>,
    /// What the footer has of the slides of a file, if anything.
    pub(crate) taken: Taken,
    /// How much larger than usual the element being laid out is, because
    /// the slide has room for it.
    pub(crate) zoom: f64,
    /// How often text was made smaller so far.
    pub(crate) squeezed: usize,
}

/// The width of the widest word of a text.
fn widest_word(text: &Text, fonts: &Fonts) -> f64 {
    let mut widest = 0.0_f64;
    for para in &text.paras {
        for run in &para.runs {
            for word in run.text.split([' ', '\n', '-']) {
                let mut one = para.clone();
                one.runs = vec![Run {
                    text: word.to_owned(),
                    ..run.clone()
                }];
                let probe = Text {
                    paras: vec![one],
                    insets: [0.0; 4],
                    ..Text::empty()
                };
                widest = widest.max(crate::text::natural_width(&probe, fonts));
            }
        }
    }
    widest
}

/// Gives what is written in the first accent colour another one.
fn recolor(text: &mut Text, color: Color) {
    for run in text.paras.iter_mut().flat_map(|p| &mut p.runs) {
        let own = &mut run.style.color;
        if own.base == kheru_ooxml::color::ColorBase::Scheme(SchemeColor::Accent(1)) {
            *own = Color {
                alpha: own.alpha,
                ..color
            };
        }
    }
}

/// Whether the usual text cannot be read on a background, but text in the
/// colour of the usual background can.
fn asks_to_turn(design: &Design, background: Option<&Fill>) -> bool {
    let [text, paper] = [SchemeColor::Tx1, SchemeColor::Bg1].map(|c| design.slot(c));
    let asks = |c: &Color| {
        let on = design.rgb_over(c, paper);
        contrast(on, text) < 3.0 && contrast(on, paper) >= 4.5
    };
    match background {
        Some(Fill::Solid(c)) => asks(c),
        Some(Fill::Gradient(g)) => g.stops.iter().all(|s| asks(&s.1)),
        _ => false,
    }
}

/// A colour of one design as the other one, whose colours have changed
/// places, names it.
fn same_color(from: &Design, to: &Design, color: Color) -> Color {
    use kheru_ooxml::color::ColorBase::Scheme;
    let Scheme(slot) = color.base else {
        return color;
    };
    let wanted = from.slot(slot);
    let slots = [
        slot,
        SchemeColor::Bg1,
        SchemeColor::Tx1,
        SchemeColor::Bg2,
        SchemeColor::Tx2,
    ]
    .into_iter()
    .chain((1..=6).map(SchemeColor::Accent));
    let same = slots.into_iter().find(|s| to.slot(*s) == wanted);
    same.map_or_else(
        || {
            let [r, g, b] = from.rgb(&color);
            Color {
                alpha: color.alpha,
                ..Color::rgb(r, g, b)
            }
        },
        |s| Color {
            base: Scheme(s),
            ..color
        },
    )
}

/// How strongly a picture behind a slide is covered where its text stands.
const SHADE: f64 = 0.84;

/// The veil between a picture behind the slide and what stands on it: strong
/// where that is, and thin where the picture has the slide to itself.
fn veil(shapes: &[Shape], (color, shade): (Color, f64), design: &Design) -> Shape {
    let (width, height) = (design.size.width, design.size.height);
    let (mut left, mut right) = (f64::MAX, 0.0f64);
    let mut all = Vec::new();
    crate::scene::flat(shapes, &mut all);
    for shape in all.iter().filter(|s| !s.unseen) {
        let at = match &shape.kind {
            ShapeKind::Text(t) if t.fill.is_none() && !t.text.is_blank() => {
                crate::check::words(&t.text, shape.frame, design)
            }
            ShapeKind::Text(t) if t.text.is_blank() && shape.decorative => continue,
            _ => shape.frame,
        };
        (left, right) = (left.min(at.x), right.max(at.right()));
    }
    let frame = Rect::new(0.0, 0.0, width, height);
    let mut veil = Shape::block("Shade", frame, Geometry::rect(), color.with_alpha(shade));
    // How strong it is from the side of the text on: full as far as that
    // reaches, then falling softly, as eyes see an edge at once.
    let (angle, end) = if right > 0.0 && right < width * 0.8 {
        (0, right / width + 0.03)
    } else if right > 0.0 && left > width * 0.2 {
        (180, 1.0 - left / width + 0.03)
    } else {
        return veil;
    };
    const STEPS: u32 = 8;
    let thin = 0.1 + 0.5 * end * end;
    let mut stops = vec![(0, color.with_alpha(shade))];
    for i in 0..=STEPS {
        let t = f64::from(i) / f64::from(STEPS);
        let soft = t * t * (3.0 - 2.0 * t);
        let at = end + (1.0 - end) * t;
        stops.push((
            (at.clamp(0.0, 1.0) * 100_000.0).round() as u32,
            color.with_alpha(shade * (1.0 - (1.0 - thin) * soft)),
        ));
    }
    if let ShapeKind::Text(t) = &mut veil.kind {
        t.fill = Some(Fill::Gradient(Gradient {
            stops,
            kind: GradientKind::Linear(angle * 60_000),
        }));
    }
    veil
}

/// How much larger than usual an element may be set where there is room;
/// nothing for elements whose size is their own or that fill their room
/// anyway. Small print becomes as large as text, not larger.
fn most_zoom(block: &Block) -> Option<f64> {
    // What says how large it is stays so.
    if block
        .place()
        .is_some_and(|p| p.width.is_some() || p.height.is_some())
    {
        return None;
    }
    match block {
        Block::Numbers(_) | Block::Cards(_) | Block::Timeline(_) | Block::Team(_) => Some(1.5),
        Block::Diagram(_) => Some(crate::diagram::MOST_ZOOM),
        Block::Status(_) | Block::Quote(_) => Some(1.4),
        Block::Table(_) => Some(1.3),
        _ => None,
    }
}

/// Whether the picture of a slide fills the place the layout has for it. One
/// that says how large it is keeps its shape.
fn fills(p: &crate::model::Picture) -> bool {
    let sized = !p.place.is_explicit() && (p.place.width.is_some() || p.place.height.is_some());
    p.fit == crate::model::PictureFit::Contain && p.mask == Mask::None && !sized
}

/// Stands for the slide number in a footer taken from a file.
pub(crate) const NUMBER_SIGN: char = '\u{F8FF}';

/// What the footer of an added slide has of the slides of the file.
#[derive(Default)]
pub(crate) struct Taken {
    /// Whether the text is theirs.
    pub text: bool,
    /// The kind of field their date is, if it is one.
    pub date_field: Option<&'static str>,
}

/// A footer with the slide number at its place.
fn numbered(text: &str) -> Inline {
    let mut out = Vec::new();
    for (i, piece) in text.split(NUMBER_SIGN).enumerate() {
        if i > 0 {
            out.push(Span::SlideNumber);
        }
        if !piece.is_empty() {
            out.push(Span::Text(piece.to_owned()));
        }
    }
    Inline(out)
}

/// How often the same is said of different places.
const MAX_SAME: usize = 10;

/// The shapes one entry of a content became, and the numbers their effects
/// have: those after `before`, up to `after`.
struct Made {
    entry: usize,
    shapes: Vec<Shape>,
    before: u32,
    after: u32,
}

/// Moves the numbers of effects from `old` on so that they begin at `new`.
fn renumber(shapes: &mut [Shape], old: u32, new: u32) {
    for shape in shapes {
        for e in &mut shape.effects {
            e.seq = e.seq.saturating_sub(old).saturating_add(new);
        }
        if let ShapeKind::Group(inner) = &mut shape.kind {
            renumber(inner, old, new);
        }
    }
}

/// A piece of content in a column: text that shares a box, or one element.
enum Segment<'b> {
    Text(Vec<(&'b Block, usize)>),
    Element(&'b Block, usize),
}

/// How much room a segment wants.
struct Want {
    /// The height it needs at least.
    min: f64,
    /// The height it would like.
    pref: f64,
    /// Whether it takes any room left over.
    grows: bool,
}

/// What is left of a region beside something that lies in it: the largest
/// part above, below or to a side. All of it, if too little is left.
fn beside(region: Rect, taken: Rect, gap: f64) -> Rect {
    let size = |r: &Rect| r.w.max(0.0) * r.h.max(0.0);
    if region.overlap(&taken) <= 0.0 {
        return region;
    }
    let parts = [
        Rect::new(
            region.x,
            taken.bottom() + gap,
            region.w,
            region.bottom() - taken.bottom() - gap,
        ),
        Rect::new(region.x, region.y, region.w, taken.y - gap - region.y),
        Rect::new(
            taken.right() + gap,
            region.y,
            region.right() - taken.right() - gap,
            region.h,
        ),
        Rect::new(region.x, region.y, taken.x - gap - region.x, region.h),
    ];
    parts
        .into_iter()
        .filter(|r| size(r) >= size(&region) * 0.3 && r.h >= 100.0 && r.w >= 100.0)
        .max_by(|a, b| size(a).total_cmp(&size(b)))
        .unwrap_or(region)
}

pub(crate) fn rounded(frame: Rect, radius: f64) -> Geometry {
    let short = frame.w.min(frame.h).max(1.0);
    let adj = ((radius / short) * 100_000.0).round().clamp(0.0, 50_000.0) as i64;
    Geometry::Preset("roundRect", vec![("adj", adj)])
}

/// The outline of a box, with round corners if it has a radius.
fn box_outline(radius: Option<f64>, frame: Rect) -> Geometry {
    match radius {
        Some(r) if r > 0.0 => rounded(frame, r),
        _ => Geometry::rect(),
    }
}

pub(crate) fn fill_of(spec: &FillSpec) -> Fill {
    match spec {
        FillSpec::None => Fill::None,
        FillSpec::Solid(c) => Fill::Solid(*c),
        FillSpec::Gradient(g) => {
            let n = g.stops.len().max(2) - 1;
            Fill::Gradient(Gradient {
                stops: g
                    .stops
                    .iter()
                    .enumerate()
                    .map(|(i, p)| ((i * 100_000 / n) as u32, p.0))
                    .collect(),
                kind: match g.kind {
                    crate::values::GradientKind::Linear => GradientKind::Linear(angle(g.angle)),
                    crate::values::GradientKind::Radial => GradientKind::Radial,
                },
            })
        }
    }
}

pub(crate) fn line_of(spec: &StrokeSpec, default_color: Color, default_width: f64) -> Line {
    match spec {
        StrokeSpec::None => Line::none(),
        StrokeSpec::Line(p) => Line {
            width: Some(Emu::from_pt(p.thickness.map_or(default_width, |t| t.0))),
            fill: Some(Fill::Solid(p.paint.map_or(default_color, |c| c.0))),
            dash: p.dash.map(crate::values::Dash::preset),
            ..Line::default()
        },
    }
}

/// The preset shape for a word in JSON.
fn preset_of(word: &str) -> Option<&'static str> {
    let short = match word.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
        "rect" | "rectangle" | "box" => "rect",
        "rounded" | "rounded_rect" | "round_rect" => "roundRect",
        "ellipse" | "circle" | "oval" => "ellipse",
        "triangle" => "triangle",
        "diamond" => "diamond",
        "arrow_right" | "arrow" => "rightArrow",
        "arrow_left" => "leftArrow",
        "arrow_up" => "upArrow",
        "arrow_down" => "downArrow",
        "chevron" => "chevron",
        "tag" | "arrow_pentagon" => "homePlate",
        "star" => "star5",
        "hexagon" => "hexagon",
        "cloud" => "cloud",
        "callout" => "wedgeRoundRectCallout",
        "heart" => "heart",
        "plus" => "plus",
        "pill" => "roundRect",
        _ => "",
    };
    if short.is_empty() {
        kheru_ooxml::drawing::preset(word.trim())
    } else {
        Some(short)
    }
}

/// The most characters a description for people who cannot see has.
pub(crate) const MAX_ALT: usize = 2000;

/// The most bytes one comment or answer has.
const MAX_COMMENT_BYTES: usize = 5000;
/// The most answers one comment has.
const MAX_REPLIES: usize = 100;

/// Whether a name or initials can sign a comment: 1 to `most` characters
/// on one line.
fn signs(text: &str, most: usize) -> bool {
    // Marks that end a line or turn the direction of what follows them
    // could make a name look like another one.
    let misleads = |c: char| {
        c.is_control()
            || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    !text.is_empty() && text.chars().count() <= most && !text.chars().any(misleads)
}

/// The initials of a name: the first letters of its first three words.
fn initials_of(name: &str) -> String {
    let made: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .flat_map(char::to_uppercase)
        .take(3)
        .collect();
    if made.is_empty() {
        "A".to_owned()
    } else {
        made
    }
}

/// A day or a moment as `2026-01-31T12:00:00Z`, if it is one that exists.
pub(crate) fn moment(given: &str) -> Option<String> {
    let d = given.trim();
    let full = if d.len() == 10 {
        format!("{d}T00:00:00Z")
    } else {
        d.to_owned()
    };
    if !kheru_ooxml::docprops::is_w3c_datetime(&full) {
        return None;
    }
    let number = |from: usize, to: usize| full[from..to].parse::<u32>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (year >= 1900 && day <= days).then_some(full)
}

/// The names shapes can have, for hints.
const SHAPE_WORDS: &[&str] = &[
    "rect",
    "rounded",
    "ellipse",
    "triangle",
    "diamond",
    "arrow_right",
    "arrow_left",
    "arrow_up",
    "arrow_down",
    "chevron",
    "pentagon",
    "star",
    "hexagon",
    "cloud",
    "callout",
    "heart",
    "plus",
    "pill",
];

/// Whether the element is made of parts that would each turn by itself, or
/// is one PowerPoint cannot turn.
fn stands_upright(block: &Block) -> bool {
    matches!(
        block,
        Block::Table(_)
            | Block::Chart(_)
            | Block::Numbers(_)
            | Block::Timeline(_)
            | Block::Status(_)
            | Block::Cards(_)
            | Block::Team(_)
            | Block::Quote(_)
            | Block::Columns(_)
    )
}

/// The field of a slide a main element comes from.
fn field_of(block: &Block) -> &'static str {
    match block {
        Block::Chart(_) => "chart",
        Block::Diagram(_) => "diagram",
        Block::Code(_) => "code",
        Block::Equation(_) => "equation",
        Block::Table(_) => "table",
        Block::Numbers(_) => "numbers",
        Block::Timeline(_) => "timeline",
        _ => "team",
    }
}

impl<'a> Builder<'a> {
    /// A builder for a presentation of `slide_count` slides.
    pub fn new(design: &'a Design, doc: &Document, assets: &'a Assets, limits: &'a Limits) -> Self {
        let mut builder = Self {
            design,
            main: design,
            master: 0,
            usual: 0,
            fonts: design.fonts(),
            assets,
            limits,
            media: Vec::new(),
            clips: Vec::new(),
            values: None,
            media_index: BTreeMap::new(),
            clip_index: BTreeMap::new(),
            drawn_index: BTreeMap::new(),
            svg_told: std::collections::BTreeSet::new(),
            bitmaps: BTreeMap::new(),
            tried: Vec::new(),
            media_bytes: 0,
            errors: Vec::new(),
            warnings: Vec::new(),
            fit: doc.fit,
            lang: doc.lang.clone(),
            slide_count: doc.slides.len(),
            signer: doc
                .info
                .author
                .0
                .iter()
                .map(|a| a.trim())
                .find(|a| signs(a, 255))
                .map(str::to_owned),
            signed: doc.info.date.as_deref().and_then(moment),
            comments: 0,
            newer_comments: doc
                .slides
                .iter()
                .chain(doc.changes.iter().filter_map(|c| c.add.as_deref()))
                .flat_map(|s| &s.comments)
                .chain(doc.changes.iter().flat_map(|c| &c.comments))
                .any(|c| c.0.settled),
            groups: 0,
            pending: Vec::new(),
            group_depth: 0,
            transition: None,
            effect_seq: 0,
            effects: 0,
            elements: 0,
            paragraphs: 0,
            run_count: 0,
            chart_points: 0,
            outline_pieces: 0,
            drawn_shapes: 0,
            diagram_nodes: 0,
            diagrams: BTreeMap::new(),
            composed: Vec::new(),
            icons_in_text: false,
            last_mark: 0,
            own_icons: Vec::new(),
            winding: crate::wind::WORK,
            code_bytes: 0,
            dropped: 0,
            stopped: false,
            deadline: None,
            current: 0,
            ground: None,
            slide_path: None,
            taken: Taken::default(),
            zoom: 1.0,
            squeezed: 0,
        };
        builder.own_icons(&doc.icons);
        if let Some(name) = &doc.master {
            builder.usual = builder.master_named(name, "/master");
        }
        // Looked at once, not for every slide that uses it.
        if let Some(t) = &doc.transition {
            builder.transition = builder.transition(t, "/transition");
        }
        builder
    }

    /// Whether the work has to stop: a limit over the whole presentation is
    /// reached, or the time is up.
    pub fn spent(&mut self) -> bool {
        if !self.stopped
            && let Some(end) = self.deadline
            && std::time::Instant::now() > end
        {
            let seconds = self.limits.max_time.unwrap_or_default().as_secs_f64();
            self.stop("", format!("the work took longer than {seconds} seconds"));
        }
        self.stopped
    }

    /// Counts text that is put into a file that exists against the limits
    /// for the whole presentation. Says whether the work may go on.
    pub(crate) fn count_added(&mut self, paragraphs: usize, runs: usize, path: &str) -> bool {
        self.paragraphs = self.paragraphs.saturating_add(paragraphs);
        self.run_count = self.run_count.saturating_add(runs);
        if self.paragraphs > self.limits.max_paragraphs {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} paragraphs",
                    self.limits.max_paragraphs
                ),
            );
        } else if self.run_count > self.limits.max_runs {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} pieces of formatted text",
                    self.limits.max_runs
                ),
            );
        }
        !self.stopped
    }

    /// Reports a reached limit and ends the work.
    pub(crate) fn stop(&mut self, path: &str, message: String) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        // This one has to be seen, however many came before it.
        self.errors.truncate(crate::decode::MAX_PROBLEMS - 1);
        self.errors.push(Problem {
            path: path.to_owned(),
            message,
            hint: Some("split the presentation into several files".into()),
        });
    }

    /// Ends the work: says so if there were more problems than are shown.
    pub fn close(&mut self) {
        if self.dropped > 0 {
            let note = Problem {
                path: String::new(),
                message: format!("{} more problems are not shown", self.dropped),
                hint: None,
            };
            if self.errors.is_empty() {
                self.warnings.push(note);
            } else {
                self.errors.push(note);
            }
        }
    }

    /// Runs a layout only to measure it: what it reports is forgotten, and
    /// so are the pictures it failed to load, so that the real layout
    /// reports them.
    pub(crate) fn trial<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        let (errors, warnings, dropped) = (self.errors.len(), self.warnings.len(), self.dropped);
        let tried = self.tried.len();
        let pending = self.pending.len();
        let told = self.svg_told.clone();
        let (elements, paragraphs, runs, points, pieces) = (
            self.elements,
            self.paragraphs,
            self.run_count,
            self.chart_points,
            self.outline_pieces,
        );
        let out = run(self);
        self.pending.truncate(pending);
        if !self.stopped {
            self.errors.truncate(errors);
            self.warnings.truncate(warnings);
            self.dropped = dropped;
            // What was told here is forgotten, and has to be told again.
            self.svg_told = told;
            // Only what this run tried is looked at, however many pictures
            // failed before.
            for (clip, key) in self.tried.drain(tried..) {
                let index = if clip {
                    &mut self.clip_index
                } else {
                    &mut self.media_index
                };
                if index.get(&key) == Some(&crate::parts::FAILED) {
                    index.remove(&key);
                }
            }
            self.elements = elements;
            self.paragraphs = paragraphs;
            self.run_count = runs;
            self.chart_points = points;
            self.outline_pieces = pieces;
        }
        out
    }

    pub(crate) fn error(&mut self, path: &str, message: impl Into<String>, hint: Option<&str>) {
        if self.errors.len() < crate::decode::MAX_PROBLEMS {
            self.errors.push(Problem {
                path: path.to_owned(),
                message: message.into(),
                hint: hint.map(str::to_owned),
            });
        } else {
            self.dropped += 1;
        }
    }

    pub(crate) fn warn(&mut self, path: &str, message: impl Into<String>, hint: Option<&str>) {
        if self.warnings.len() < crate::decode::MAX_PROBLEMS {
            // The same words again and again must not hide the others.
            let message = message.into();
            let mut same = self.warnings.iter().filter(|w| w.message == message);
            if same.clone().any(|w| w.path == path) || same.nth(MAX_SAME - 1).is_some() {
                return;
            }
            self.warnings.push(Problem {
                path: path.to_owned(),
                message,
                hint: hint.map(str::to_owned),
            });
        }
    }

    /// A number that ties the shapes of one composed element together.
    /// A description as it is written: without spaces around it, and cut
    /// where it is longer than a description may be. An empty one stays
    /// empty.
    pub(crate) fn described(&mut self, alt: Option<&str>, path: &str) -> Option<String> {
        let alt = alt?.trim();
        if alt.chars().count() > MAX_ALT {
            self.warn(
                &format!("{path}/alt"),
                format!("the description is longer than {MAX_ALT} characters and was cut"),
                Some("say in a sentence or two what is to be seen"),
            );
        }
        Some(alt.chars().take(MAX_ALT).collect())
    }

    pub(crate) fn group(&mut self) -> usize {
        self.groups += 1;
        self.groups
    }

    pub(crate) fn scale(&self) -> f64 {
        self.design.tokens.scale * self.zoom
    }

    /// The same without what an element is enlarged by: how many things stand
    /// side by side does not depend on that.
    pub(crate) fn plain_scale(&self) -> f64 {
        self.design.tokens.scale
    }

    /// A font size of the design's scale, rounded to half points.
    pub(crate) fn pt(&self, size: f64) -> f64 {
        crate::design::scaled(size, self.scale())
    }

    // ----- text -----

    pub(crate) fn apply(&mut self, chars: &mut CharStyle, style: &TextStyle, path: &str) {
        if let Some(f) = &style.font {
            let name = f.trim();
            if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
                self.error(path, "a font name is 1 to 64 characters long", None);
            } else {
                chars.font = FontRef::from_name(name);
            }
        }
        if let Some(s) = style.size {
            if (1.0..=400.0).contains(&s.0) {
                chars.size = s.0;
            } else {
                self.error(path, "a font size is 1 to 400 points", None);
            }
        }
        if let Some(w) = style.weight {
            chars.bold = w.is_bold();
        }
        if let Some(i) = style.italic {
            chars.italic = i;
        }
        if let Some(c) = style.color {
            chars.color = c.0;
            chars.chosen = true;
        }
        if let Some(u) = style.underline {
            chars.underline = u;
        }
        if let Some(s) = style.strike {
            chars.strike = s;
        }
        if let Some(h) = style.highlight {
            chars.highlight = Some(h.0);
        }
        if let Some(t) = style.tracking {
            chars.tracking = t.0.clamp(-20.0, 100.0);
        }
        if let Some(c) = style.case {
            chars.upper = c == Case::Upper;
        }
        if let Some(s) = style.smallcaps {
            chars.smallcaps = s;
        }
        if let Some(l) = &style.lang {
            if kheru_ooxml::text::is_lang(l) {
                chars.lang = Some(l.clone());
            } else {
                self.error(
                    path,
                    format!("\"{l}\" is not a language code"),
                    Some("use a code such as \"en-US\" or \"de\""),
                );
            }
        }
    }

    pub(crate) fn apply_para(&self, para: &mut ParaStyle, style: &TextStyle) {
        if let Some(a) = style.align {
            para.align = a;
        }
        if let Some(l) = style.leading {
            para.leading = l.0.clamp(0.5, 5.0);
        }
        if let Some(d) = style.dir {
            para.rtl = d == Dir::Rtl;
            if para.rtl && style.align.is_none() && para.align == Align::Left {
                para.align = Align::Right;
            }
        }
    }

    pub(crate) fn link_target(&mut self, to: &str, path: &str) -> Option<LinkTarget> {
        let t = to.trim();
        if let Some(slide) = t.strip_prefix('#') {
            return match slide.to_lowercase().as_str() {
                "next" => Some(LinkTarget::Jump("nextslide")),
                "previous" | "prev" => Some(LinkTarget::Jump("previousslide")),
                "first" => Some(LinkTarget::Jump("firstslide")),
                "last" => Some(LinkTarget::Jump("lastslide")),
                n => match n.parse::<usize>() {
                    Ok(n) if (1..=self.slide_count).contains(&n) => Some(LinkTarget::Slide(n - 1)),
                    _ => {
                        self.error(
                            path,
                            format!("\"{to}\" is not a slide of this presentation"),
                            Some(&format!("slides are numbered #1 to #{}", self.slide_count)),
                        );
                        None
                    }
                },
            };
        }
        let lower = t.to_lowercase();
        let allowed = ["https://", "http://", "mailto:", "tel:"]
            .iter()
            .any(|s| lower.starts_with(s));
        if !allowed || t.len() > 2048 || t.chars().any(|c| c.is_control() || c.is_whitespace()) {
            self.error(
                path,
                "a link leads to an https, http, mailto or tel address, or to a slide such as \"#3\"",
                None,
            );
            return None;
        }
        // Addresses are written in plain ASCII: everything else, and the
        // few characters an address may not hold, is percent-encoded.
        let mut url = String::with_capacity(t.len());
        for c in t.chars() {
            if c.is_ascii() && !"\"<>\\^`{|}".contains(c) {
                url.push(c);
            } else {
                let mut bytes = [0u8; 4];
                for b in c.encode_utf8(&mut bytes).bytes() {
                    url.push_str(&format!("%{b:02X}"));
                }
            }
        }
        Some(LinkTarget::Url(url))
    }

    /// Turns a line of text into runs.
    pub(crate) fn runs(&mut self, inline: &Inline, base: &CharStyle, path: &str) -> Vec<Run> {
        let mut out = Vec::new();
        if self.spent() {
            return out;
        }
        self.runs_into(inline, base, None, path, &mut out);
        self.tell_markdown(crate::markdown::of_inline(inline), path);
        self.count_text(&out, path);
        self.paragraphs += 1;
        self.run_count += out.len();
        if self.paragraphs > self.limits.max_paragraphs {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} paragraphs",
                    self.limits.max_paragraphs
                ),
            );
        } else if self.run_count > self.limits.max_runs {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} pieces of formatted text",
                    self.limits.max_runs
                ),
            );
        }
        out
    }

    /// Says that Markdown is shown as it is written.
    pub(crate) fn tell_markdown(&mut self, found: Option<crate::markdown::Sign>, path: &str) {
        if let Some((sign, hint)) = found {
            self.warn(
                path,
                format!(
                    "Markdown is not read: \"{}\" shows on the slide",
                    sign.trim()
                ),
                Some(hint),
            );
        }
    }

    /// Says which properties of a piece of a line hold for whole lines only.
    fn whole_lines(&mut self, style: &TextStyle, path: &str) {
        for (key, given) in [
            ("align", style.align.is_some()),
            ("leading", style.leading.is_some()),
            ("dir", style.dir.is_some()),
        ] {
            if given {
                self.warn(
                    path,
                    format!("\"{key}\" holds for whole lines and is not used by a piece of one"),
                    Some("give it to the paragraph or the element the piece stands in"),
                );
            }
        }
    }

    fn runs_into(
        &mut self,
        inline: &Inline,
        style: &CharStyle,
        link: Option<&(LinkTarget, Option<String>)>,
        path: &str,
        out: &mut Vec<Run>,
    ) {
        for span in &inline.0 {
            match span {
                Span::Text(t) => {
                    if !t.is_empty() {
                        out.push(Run {
                            kind: RunKind::Text,
                            text: t.clone(),
                            style: style.clone(),
                            link: link.cloned(),
                        });
                    }
                }
                Span::Break => out.push(Run {
                    kind: RunKind::Break,
                    text: String::new(),
                    style: style.clone(),
                    link: None,
                }),
                Span::SlideNumber => out.push(Run {
                    kind: RunKind::SlideNumber,
                    text: (self.current + 1).to_string(),
                    style: style.clone(),
                    link: None,
                }),
                Span::Icon(i) => {
                    let Some(icon) = i.icon else { continue };
                    if !self.icons_in_text {
                        self.warn(
                            path,
                            "an icon can stand in the text of a slide only; here it is left out",
                            None,
                        );
                        continue;
                    }
                    let mut inner = style.clone();
                    if let Some(crate::values::Paint(color)) = i.color {
                        inner.color = color;
                        inner.chosen = true;
                    }
                    let alt = i.alt.clone().filter(|a| !a.trim().is_empty());
                    out.push(Run {
                        kind: RunKind::Icon(Box::new(crate::inline::InlineIcon {
                            icon,
                            alt,
                            path: path.to_owned(),
                            placed: false,
                        })),
                        text: "\u{A0}".into(),
                        style: inner,
                        link: link.cloned(),
                    });
                }
                Span::Math(m) => {
                    let mut inner = style.clone();
                    self.apply(&mut inner, &m.0.style, path);
                    self.whole_lines(&m.0.style, path);
                    self.formula_losses(&m.1, path);
                    // Every part of a formula counts as a piece of text.
                    self.run_count += m.1.parts();
                    out.push(Run {
                        kind: RunKind::Math(m.1.clone()),
                        text: m.words().to_owned(),
                        style: inner,
                        link: link.cloned(),
                    });
                }
                Span::Styled(s) => {
                    self.whole_lines(&s.style, path);
                    let mut inner = style.clone();
                    match s.kind.as_str() {
                        "strong" => inner.bold = true,
                        "emph" => inner.italic = true,
                        "underline" => inner.underline = true,
                        "strike" => inner.strike = true,
                        "highlight" => inner.highlight = Some(Color::rgb(0xFD, 0xE6, 0x8A)),
                        "sub" => inner.baseline = -25_000,
                        "super" => inner.baseline = 30_000,
                        "code" => inner.font = FontRef::Named(self.design.code_font.clone()),
                        _ => {}
                    }
                    self.apply(&mut inner, &s.style, path);
                    self.runs_into(&s.text, &inner, link, path, out);
                }
                Span::Link(l) => {
                    let Some(target) = self.link_target(&l.to, path) else {
                        continue;
                    };
                    let mut inner = style.clone();
                    inner.color = Color::scheme(SchemeColor::Hlink);
                    inner.underline = true;
                    self.apply(&mut inner, &l.style, path);
                    self.whole_lines(&l.style, path);
                    let tip = l
                        .tooltip
                        .clone()
                        .filter(|t| !t.is_empty() && t.len() <= 255);
                    let pair = (target, tip);
                    if l.text.is_empty() {
                        out.push(Run {
                            kind: RunKind::Text,
                            text: l.to.clone(),
                            style: inner,
                            link: Some(pair),
                        });
                    } else {
                        self.runs_into(&l.text, &inner, Some(&pair), path, out);
                    }
                }
            }
        }
    }

    fn count_text(&mut self, runs: &[Run], path: &str) {
        let chars: usize = runs.iter().map(|r| r.text.len()).sum();
        if chars > self.limits.max_text_bytes {
            self.error(
                path,
                format!(
                    "one line of text is longer than {} bytes",
                    self.limits.max_text_bytes
                ),
                None,
            );
        }
    }

    /// One paragraph in a level style.
    pub(crate) fn para(
        &mut self,
        inline: &Inline,
        level: &LevelStyle,
        style: &TextStyle,
        path: &str,
    ) -> Para {
        let mut chars = level.chars.clone();
        if chars.lang.is_none() {
            chars.lang.clone_from(&self.lang);
        }
        let mut base = level.clone();
        base.chars.lang.clone_from(&chars.lang);
        self.apply(&mut chars, style, path);
        let mut para = level.para.clone();
        self.apply_para(&mut para, style);
        Para {
            level: 0,
            depth: 0,
            style: para,
            runs: self.runs(inline, &chars, path),
            base,
        }
    }

    /// The level style a list uses at a depth when the box has none of its own.
    fn list_level(&self, first: &LevelStyle, depth: u8) -> LevelStyle {
        let mut l = first.clone();
        let size = (first.chars.size * 0.92_f64.powi(i32::from(depth)) * 2.0).round() / 2.0;
        l.chars.size = size.max(first.chars.size * 0.7);
        let hang = first.chars.size * 1.1;
        l.para.margin = hang * f64::from(depth + 1);
        l.para.indent = -hang;
        l.para.marker = Marker::Char(
            if depth.is_multiple_of(2) {
                "•"
            } else {
                "–"
            }
            .to_owned(),
        );
        l.para.marker_color = Some(Color::scheme(SchemeColor::Accent(1)));
        l.para.before = first.chars.size * if depth == 0 { 0.35 } else { 0.2 };
        l
    }

    /// Turns text blocks into paragraphs.
    ///
    /// `levels` are the styles of the box by list level. If they carry
    /// markers (a body placeholder), lists inherit them and plain paragraphs
    /// switch them off; if not, lists bring their own.
    pub(crate) fn paragraphs(
        &mut self,
        blocks: &[(&Block, usize)],
        levels: &[LevelStyle],
        style: &TextStyle,
        path: &str,
        out: &mut Vec<Para>,
    ) {
        for (block, index) in blocks {
            let path = format!("{path}/{index}");
            self.block_paragraphs(block, levels, style, 0, &path, out);
        }
    }

    fn block_paragraphs(
        &mut self,
        block: &Block,
        levels: &[LevelStyle],
        style: &TextStyle,
        depth: u8,
        path: &str,
        out: &mut Vec<Para>,
    ) {
        if self.spent() {
            return;
        }
        let first = &levels[0];
        let marked = first.para.marker != Marker::None;
        let level_at = |b: &Self, d: u8| -> LevelStyle {
            if marked {
                levels[usize::from(d).min(levels.len() - 1)].clone()
            } else {
                b.list_level(first, d)
            }
        };
        match block {
            Block::Par(p) => {
                let merged = style.merged(&p.style);
                let mut para = self.para(&p.text, first, &merged, path);
                // A plain paragraph carries no marker, even in a box whose
                // levels have one.
                para.style.marker = Marker::None;
                para.style.marker_color = para.base.para.marker_color;
                para.style.margin = 0.0;
                para.style.indent = 0.0;
                if depth > 0 {
                    // A further paragraph of a list item lines up with its text.
                    let l = level_at(self, depth - 1);
                    para.style.margin = l.para.margin;
                    para.style.before = l.para.before * 0.5;
                    if !marked {
                        for r in &mut para.runs {
                            if (r.style.size - first.chars.size).abs() < 0.01 {
                                r.style.size = l.chars.size;
                            }
                        }
                    }
                }
                out.push(para);
            }
            Block::Heading(h) => {
                let merged = style.merged(&h.style);
                let mut para = self.para(&h.text, first, &merged, path);
                para.style.marker = Marker::None;
                para.style.marker_color = para.base.para.marker_color;
                para.style.margin = 0.0;
                para.style.indent = 0.0;
                let grow = match h.level {
                    0 | 1 => 1.15,
                    2 => 1.0,
                    _ => 0.9,
                };
                for r in &mut para.runs {
                    if h.style.weight.is_none() {
                        r.style.bold = true;
                    }
                    if h.style.size.is_none() {
                        r.style.size = (r.style.size * grow * 2.0).round() / 2.0;
                    }
                }
                para.style.before = first.chars.size * if out.is_empty() { 0.0 } else { 0.8 };
                out.push(para);
            }
            Block::List(_) | Block::Enum(_) => {
                if depth >= 9 {
                    self.error(path, "lists are nested at most nine levels deep", None);
                    return;
                }
                let level = level_at(self, depth);
                // An icon is drawn for each colour it comes in.
                let mut sign = None;
                let (items, own_style, marker) = match block {
                    Block::List(l) => {
                        let named = |b: &Self, m: &str| {
                            let own = b.own_icons.iter().map(|(n, ..)| n.as_str());
                            Icon::named(m, own)
                        };
                        let marker = match l.marker.as_deref().map(str::trim) {
                            Some(m)
                                if m.chars().count() == 1 && !m.chars().any(char::is_control) =>
                            {
                                Some(Marker::Char(m.to_owned()))
                            }
                            Some(m) => match named(self, m) {
                                Some(icon) => {
                                    sign = Some(icon);
                                    None
                                }
                                None => {
                                    self.error(
                                        &format!("{path}/marker"),
                                        "a marker is one character or the name of an icon",
                                        Some("for example \"•\", \"–\" or \"check\""),
                                    );
                                    None
                                }
                            },
                            None => None,
                        };
                        (&l.items, &l.style, marker)
                    }
                    Block::Enum(e) => {
                        let start = e.start.clamp(1, 32_767);
                        (
                            &e.items,
                            &e.style,
                            Some(Marker::Number(e.numbering.scheme(), start)),
                        )
                    }
                    _ => return,
                };
                let merged = style.merged(own_style);
                for (i, item) in items.iter().enumerate() {
                    let item_path = format!("{path}/items/{i}");
                    let mut first_text = true;
                    if item.is_empty() {
                        continue;
                    }
                    let item_start = out.len();
                    for (j, inner) in item.0.iter().enumerate() {
                        let inner_path = format!("{item_path}/{j}");
                        match inner {
                            Block::Par(p) if first_text => {
                                first_text = false;
                                let m = merged.merged(&p.style);
                                let mut para = self.para(&p.text, &level, &m, &inner_path);
                                para.level = if marked { depth } else { 0 };
                                let mark = match sign {
                                    // Like a character, it follows the text
                                    // it stands before.
                                    Some(icon) => {
                                        let color = level.para.marker_color.unwrap_or_else(|| {
                                            para.runs
                                                .first()
                                                .map_or(level.chars.color, |r| r.style.color)
                                        });
                                        self.icon_mark(icon, &color, &format!("{path}/marker"))
                                            .map(Marker::Picture)
                                    }
                                    None => marker.clone(),
                                };
                                if let Some(mark) = mark {
                                    para.style.marker = mark;
                                }
                                if !marked {
                                    // The box has no list levels: everything
                                    // is written on the paragraph itself.
                                    para.base = first.clone();
                                    para.base.chars.lang.clone_from(
                                        &para
                                            .runs
                                            .first()
                                            .map_or(self.lang.clone(), |r| r.style.lang.clone()),
                                    );
                                }
                                out.push(para);
                            }
                            Block::Par(_) | Block::Heading(_) | Block::List(_) | Block::Enum(_) => {
                                first_text = false;
                                self.block_paragraphs(
                                    inner,
                                    levels,
                                    &merged,
                                    depth + 1,
                                    &inner_path,
                                    out,
                                );
                            }
                            _ => self.error(
                                &inner_path,
                                "a list item holds text and further lists only",
                                Some("place other elements next to the list"),
                            ),
                        }
                    }
                    // What follows the first paragraph of an item belongs
                    // to that item.
                    for (k, para) in out.iter_mut().skip(item_start).enumerate() {
                        para.depth = if k == 0 {
                            depth
                        } else {
                            para.depth.max(depth.saturating_add(1))
                        };
                    }
                }
            }
            // An icon alone, such as a tick in a table, is a line of text.
            Block::Icon(e) => {
                self.unused(
                    "icon in a text, which is as high as its letters",
                    path,
                    &[
                        ("width", e.place.width.is_some()),
                        ("height", e.place.height.is_some()),
                        ("x", e.place.x.is_some()),
                        ("y", e.place.y.is_some()),
                        ("area", e.place.area.is_some()),
                        ("rotate", e.place.rotate.is_some()),
                        ("flip", e.place.flip.is_some()),
                        ("name", e.place.name.is_some()),
                        ("animate", !e.place.animate.list.is_empty()),
                        ("background", e.background.is_some()),
                        ("thickness", e.thickness.is_some()),
                    ],
                );
                let par = crate::model::Par {
                    text: Inline(vec![Span::Icon(Box::new(crate::model::IconInText {
                        icon: e.icon,
                        color: e.color,
                        alt: e.alt.clone(),
                    }))]),
                    style: TextStyle {
                        align: e.align,
                        ..TextStyle::default()
                    },
                };
                self.block_paragraphs(&Block::Par(par), levels, style, depth, path, out);
            }
            _ => self.error(
                path,
                "only text can be used here",
                Some("use paragraphs, headings and lists"),
            ),
        }
    }

    /// The text of a placeholder: paragraphs in its level styles.
    pub(crate) fn ph_text(
        &mut self,
        blocks: &[(&Block, usize)],
        def: &PhDef,
        style: &TextStyle,
        path: &str,
    ) -> Text {
        let mut paras = Vec::new();
        self.paragraphs(blocks, &def.levels, style, path, &mut paras);
        Text {
            paras,
            insets: def.insets,
            base_insets: Some(def.insets),
            anchor: def.anchor,
            base_anchor: Some(def.anchor),
            fit: self.fit,
            columns: 1,
            wrap: true,
        }
    }

    /// Free text: paragraphs in the style of text outside placeholders.
    pub(crate) fn free_text(
        &mut self,
        blocks: &[(&Block, usize)],
        size: f64,
        color: Color,
        style: &TextStyle,
        path: &str,
    ) -> Text {
        let mut level = self.design.other.clone();
        let base = level.clone();
        level.chars.size = size;
        level.chars.color = color;
        let mut paras = Vec::new();
        self.paragraphs(
            blocks,
            std::slice::from_ref(&level),
            style,
            path,
            &mut paras,
        );
        for p in &mut paras {
            p.base.chars.size = base.chars.size;
            p.base.chars.color = base.chars.color;
        }
        Text {
            paras,
            insets: [0.0; 4],
            fit: self.fit,
            ..Text::empty()
        }
    }

    /// One line of free text in a given style.
    pub(crate) fn line(
        &mut self,
        inline: &Inline,
        size: f64,
        bold: bool,
        color: Color,
        align: Align,
        path: &str,
    ) -> Para {
        let base = self.design.other.clone();
        let mut level = base.clone();
        level.chars.size = size;
        level.chars.bold = bold;
        level.chars.color = color;
        level.para.align = align;
        let mut p = self.para(inline, &level, &TextStyle::default(), path);
        p.base.chars.size = base.chars.size;
        p.base.chars.bold = base.chars.bold;
        p.base.chars.color = base.chars.color;
        p.base.para.align = base.para.align;
        p
    }

    /// Shrinks text until it fits a box of the given size, as far as allowed.
    /// Returns the height the text needs in the end.
    pub(crate) fn fit_text(&mut self, text: &mut Text, width: f64, height: f64, path: &str) -> f64 {
        let inner_w = (width - text.insets[0] - text.insets[2]).max(1.0);
        let inner_h = height - text.insets[1] - text.insets[3];
        let pad = text.insets[1] + text.insets[3];
        // An element is not enlarged until its words break.
        if self.zoom > 1.0 && widest_word(text, &self.fonts) > inner_w {
            self.squeezed += 1;
        }
        let mut need = measure(text, inner_w, &self.fonts).height;
        if need <= inner_h + 0.5 || text.is_blank() {
            return need + pad;
        }
        self.squeezed += 1;
        if text.fit == Fit::Shrink {
            let original = text.clone();
            for step in [0.95, 0.9, 0.85, 0.8, 0.75, 0.7, 0.65, MIN_SCALE] {
                *text = original.clone();
                text.scale(step);
                need = measure(text, inner_w, &self.fonts).height;
                if need <= inner_h + 0.5 {
                    return need + pad;
                }
            }
        }
        if text.fit != Fit::Grow {
            let lines = text.plain();
            let start: String = lines.chars().take(40).collect();
            self.warn(
                path,
                format!(
                    "the text \"{start}{}\" needs {:.0} points of height but has {:.0}",
                    if lines.chars().count() > 40 {
                        "..."
                    } else {
                        ""
                    },
                    need,
                    inner_h.max(0.0)
                ),
                Some("shorten the text, split the slide, or give the element more room"),
            );
        }
        need + pad
    }

    /// Fits text into a shape that has corners or other parts the text keeps
    /// clear of. The insets of the text are meant from the sides of the
    /// shape; those it has afterwards are the ones to write.
    pub(crate) fn fit_within(
        &mut self,
        text: &mut Text,
        geometry: &Geometry,
        frame: Rect,
        path: &str,
    ) -> f64 {
        let edges = crate::draw::text_edges(geometry, frame);
        for (inset, edge) in text.insets.iter_mut().zip(edges) {
            *inset = inset.max(edge);
        }
        let need = self.fit_text(text, frame.w, frame.h, path);
        text.insets = crate::draw::beyond(text.insets, edges);
        need
    }

    fn text_shape(&self, name: &str, frame: Rect, text: Text, path: &str) -> Shape {
        let mut s = Shape::new(
            name,
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text,
                ph: None,
                inherit_frame: false,
                geometry: Geometry::rect(),
                fill: None,
                line: None,
                effects: None,
            })),
        );
        s.path = path.to_owned();
        s
    }

    /// A box of free text.
    pub(crate) fn label(
        &self,
        name: &str,
        frame: Rect,
        paras: Vec<Para>,
        anchor: VAlign,
        path: &str,
    ) -> Shape {
        let text = Text {
            paras,
            insets: [0.0; 4],
            anchor,
            fit: Fit::Report,
            ..Text::empty()
        };
        self.text_shape(name, frame, text, path)
    }

    // ----- placement -----

    /// The frame of an element that is placed by hand.
    fn placed(&mut self, place: &Place, default: (f64, f64), path: &str) -> Rect {
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        if let Some(area) = &place.area {
            let content = self.design.content();
            let given = [
                ("x", place.x),
                ("y", place.y),
                ("width", place.width),
                ("height", place.height),
            ];
            for (key, _) in given.iter().filter(|g| g.1.is_some()) {
                self.warn(
                    &format!("{path}/{key}"),
                    format!(
                        "\"{key}\" is not used beside \"area\", which says where the element lies"
                    ),
                    Some("give one of them"),
                );
            }
            let ok = area.len() == 4
                && area.iter().all(|v| *v >= 1)
                && u32::from(area[0]) + u32::from(area[2]) <= 13
                && u32::from(area[1]) + u32::from(area[3]) <= 7;
            if !ok {
                self.error(
                    &format!("{path}/area"),
                    "an area is [column, row, columns, rows] on a grid of 12 columns and 6 rows",
                    Some("for example [1, 1, 6, 3] for the top left quarter"),
                );
                return Rect::new(content.x, content.y, default.0, default.1);
            }
            let gap = self.design.tokens.gap / 2.0;
            let cw = (content.w - gap * 11.0) / 12.0;
            let rh = (content.h - gap * 5.0) / 6.0;
            let (c, r, cs, rs) = (
                f64::from(area[0] - 1),
                f64::from(area[1] - 1),
                f64::from(area[2]),
                f64::from(area[3]),
            );
            return Rect::new(
                content.x + c * (cw + gap),
                content.y + r * (rh + gap),
                cs * cw + (cs - 1.0) * gap,
                rs * rh + (rs - 1.0) * gap,
            );
        }
        let w = place.width.map_or(default.0, |d| d.resolve(sw)).max(1.0);
        let h = place.height.map_or(default.1, |d| d.resolve(sh)).max(1.0);
        let x = place.x.map_or((sw - w) / 2.0, |d| d.resolve(sw));
        let y = place.y.map_or((sh - h) / 2.0, |d| d.resolve(sh));
        let frame = Rect::new(x, y, w, h);
        if frame.right() < 0.0 || frame.bottom() < 0.0 || x > sw || y > sh {
            self.warn(path, "the element lies outside the slide", None);
        }
        frame
    }

    pub(crate) fn finish_place(shape: &mut Shape, place: &Place) {
        if let Some(r) = place.rotate.filter(|r| r.is_finite()) {
            shape.rotate = r;
        }
        if let Some(n) = place
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
    }

    fn count_element(&mut self, path: &str) -> bool {
        if self.spent() {
            return false;
        }
        self.elements += 1;
        if self.elements > self.limits.max_elements {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} elements",
                    self.limits.max_elements
                ),
            );
        }
        !self.stopped
    }

    // ----- elements -----

    /// The height a text box needs at a width.
    fn text_box_height(&mut self, e: &TextBox, width: f64) -> f64 {
        let fonts_width = width.max(1.0);
        self.trial(|b| {
            let text = b.box_text(e, Color::scheme(SchemeColor::Tx1), "");
            b.box_height(&text, e.radius.map(|r| r.0), fonts_width)
        })
    }

    /// The height of a box with its text at a width. The corners take room
    /// from the text, and how round they can be depends on the height.
    fn box_height(&self, text: &Text, radius: Option<f64>, width: f64) -> f64 {
        let mut high = 0.0;
        // Every round adds less than a third of the one before.
        for _ in 0..16 {
            let frame = Rect::new(0.0, 0.0, width, high);
            let edges = crate::draw::text_edges(&box_outline(radius, frame), frame);
            let [left, top, right, bottom] = [0, 1, 2, 3].map(|i| text.insets[i].max(edges[i]));
            let inner = (width - left - right).max(1.0);
            let next = measure(text, inner, &self.fonts).height + top + bottom;
            if next <= high + 0.05 {
                break;
            }
            high = next;
        }
        high
    }

    /// The words of a text box, with its insets.
    fn box_text(&mut self, e: &TextBox, ink: Color, path: &str) -> Text {
        let inset = e.inset.map_or(
            if e.fill.is_some() || e.stroke.is_some() {
                12.0 * self.scale()
            } else {
                0.0
            },
            |l| l.0.clamp(0.0, 200.0),
        );
        let blocks: Vec<(&Block, usize)> = e.content.0.iter().zip(0..).collect();
        let size = self.pt(16.0);
        let mut text = self.free_text(&blocks, size, ink, &e.style, &format!("{path}/content"));
        text.insets = [inset; 4];
        text.anchor = e.valign.unwrap_or(VAlign::Top);
        text.fit = e.fit.unwrap_or(self.fit);
        text.columns = e.columns.unwrap_or(1).clamp(1, 4);
        // Paragraphs of a text box stand apart, unless the author set the
        // space.
        for p in text.paras.iter_mut().skip(1) {
            if p.style.before == 0.0 && p.style.marker == Marker::None {
                p.style.before = p.base.chars.size.max(size) * 0.45;
            }
        }
        text
    }

    fn text_box(&mut self, e: &TextBox, frame: Rect, ink: Color, path: &str) -> Shape {
        let mut text = self.box_text(e, ink, path);
        let radius = e.radius.map(|r| r.0);
        let mut frame = frame;
        if text.fit == Fit::Grow {
            frame.h = frame.h.max(self.box_height(&text, radius, frame.w));
        }
        let geometry = box_outline(radius, frame);
        self.fit_within(&mut text, &geometry, frame, path);
        let effects = self.finish(&e.finish, frame, path);
        let mut shape = Shape::new(
            "Text",
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text,
                ph: None,
                inherit_frame: false,
                geometry,
                fill: e.fill.as_ref().map(fill_of),
                line: e
                    .stroke
                    .as_ref()
                    .map(|s| line_of(s, ink.with_alpha(0.4), 1.0)),
                effects,
            })),
        );
        shape.path = path.to_owned();
        // A box without words is decoration: a screen reader passes it over.
        if matches!(&shape.kind, ShapeKind::Text(t) if t.text.is_blank()) {
            shape.alt = Some(String::new());
        }
        Self::finish_place(&mut shape, &e.place);
        shape
    }

    /// The effects of an element, from what it asks for and the theme.
    pub(crate) fn finish(&mut self, finish: &Finish, frame: Rect, path: &str) -> Option<Effects> {
        let theme = self.design.shadow;
        let shadow = finish.shadow.as_ref().and_then(|s| shadow_of(s, theme));
        let shines = |g: &&GlowSpec| g.0.radius.is_none_or(|r| r.0 > 0.0);
        let glow = finish.glow.as_ref().filter(shines).map(|GlowSpec(g)| {
            let color = g
                .paint
                .map_or(Color::scheme(SchemeColor::Accent(1)).with_alpha(0.4), |p| {
                    p.0
                });
            (Emu::from_pt(g.radius.map_or(8.0, |r| r.0)), color)
        });
        let soft_edge = finish.soft_edge.and_then(|l| {
            let at = format!("{path}/soft_edge");
            if !(0.0..=100.0).contains(&l.0) {
                self.error(&at, "0 to 100 points".to_owned(), None);
                return None;
            }
            if l.0 * 2.0 > frame.w.min(frame.h) {
                self.warn(
                    &at,
                    "the soft edges meet in the middle, so little is left to be seen",
                    Some("make it less than half of the shorter side"),
                );
            }
            (l.0 > 0.0).then(|| Emu::from_pt(l.0))
        });
        let effects = Effects {
            shadow,
            glow,
            reflection: finish.reflection.as_ref().and_then(reflection_of),
            soft_edge,
            space: finish.three_d.as_ref().and_then(crate::depth::space_of),
        };
        (effects != Effects::default()).then_some(effects)
    }

    /// The effects of cards, which the theme decides.
    pub(crate) fn card_effects(&self) -> Option<Effects> {
        if !self.design.tokens.card_shadow {
            return None;
        }
        self.design.shadow.map(|shadow| Effects {
            shadow: Some(shadow),
            ..Effects::default()
        })
    }

    fn shape_el(&mut self, e: &ShapeEl, frame: Rect, ink: Color, path: &str) -> Shape {
        let preset = preset_of(&e.shape).unwrap_or_else(|| {
            let hint = crate::decode::closest(
                &e.shape,
                SHAPE_WORDS
                    .iter()
                    .copied()
                    .chain(kheru_ooxml::drawing::PRESETS.iter().copied()),
            )
            .map(|c| format!("did you mean \"{c}\"?"));
            self.error(
                &format!("{path}/shape"),
                format!("\"{}\" is not a shape", e.shape),
                hint.as_deref(),
            );
            "rect"
        });
        let is_pill = e.shape.trim().eq_ignore_ascii_case("pill");
        let geometry = match (preset, e.radius, is_pill) {
            ("roundRect", _, true) => Geometry::Preset("roundRect", vec![("adj", 50_000)]),
            ("roundRect", Some(r), _) => rounded(frame, r.0),
            ("roundRect", None, _) => rounded(frame, self.design.tokens.radius),
            (p, Some(_), _) => {
                self.warn(
                    &format!("{path}/radius"),
                    format!("\"radius\" is not used by the shape \"{}\"", e.shape),
                    Some("the shape \"rounded\" has round corners"),
                );
                Geometry::Preset(p, Vec::new())
            }
            (p, _, _) => Geometry::Preset(p, Vec::new()),
        };
        let geometry = match &e.adjust {
            Some(a) => self.adjusted(a, preset, e, geometry, path),
            None => geometry,
        };
        self.outline(
            &crate::draw::Look {
                name: "Shape",
                content: &e.content,
                fill: e.fill.as_ref(),
                stroke: e.stroke.as_ref(),
                inset: e.inset,
                valign: e.valign,
                finish: &e.finish,
                alt: e.alt.as_deref(),
                place: &e.place,
                style: &e.style,
                ink,
                filled: true,
            },
            geometry,
            frame,
            path,
        )
    }

    /// The outline with the handles where the author wants them.
    fn adjusted(
        &mut self,
        adjust: &Adjust,
        preset: &'static str,
        e: &ShapeEl,
        usual: Geometry,
        path: &str,
    ) -> Geometry {
        let at = format!("{path}/adjust");
        let handles = handles::of(preset);
        if adjust.0.len() > handles.len() {
            let hint = (!handles.is_empty()).then(|| {
                let list: Vec<String> = handles
                    .iter()
                    .map(|h| match h {
                        Handle::Share(v) => format!("{v}"),
                        Handle::Angle(v) => format!("{v} degrees"),
                    })
                    .collect();
                format!("they usually stand at {}", list.join(", "))
            });
            self.error(
                &at,
                match handles.len() {
                    0 => format!("the shape \"{}\" has no handles", e.shape),
                    1 => format!("the shape \"{}\" has one handle", e.shape),
                    n => format!("the shape \"{}\" has {n} handles", e.shape),
                },
                hint.as_deref(),
            );
            return usual;
        }
        if e.radius.is_some() && adjust.0.iter().any(Option::is_some) && preset == "roundRect" {
            self.warn(
                &at,
                "\"adjust\" and \"radius\" both say how round the corners are; \"adjust\" counts",
                None,
            );
        }
        let Geometry::Preset(_, given) = usual else {
            return usual;
        };
        // All of them are written, also those that stay: PowerPoint cannot
        // export a shape that names only some.
        let mut list = Vec::with_capacity(handles.len() + 2);
        for (i, handle) in handles.iter().enumerate() {
            let name = handles::name(preset, i);
            let (kind, most) = match handle {
                Handle::Share(v) => (*v, 20.0),
                Handle::Angle(v) => (*v, 360.0),
            };
            let stays = given
                .iter()
                .find(|(n, _)| *n == name)
                .map_or_else(|| handle.stored(kind), |(_, v)| *v);
            let value = match adjust.0.get(i).copied().flatten() {
                None => stays,
                // Its head lies before where it ends, so PowerPoint wants an
                // angle below 0 here.
                Some(v) if preset == "leftCircularArrow" && i == 1 && (0.0..=most).contains(&v) => {
                    handle.stored(if v > 0.0 { v - 360.0 } else { v })
                }
                Some(v) if (-most..=most).contains(&v) => handle.stored(v),
                Some(_) => {
                    self.error(
                        &format!("{at}/{i}"),
                        format!("the value must lie between -{most} and {most}"),
                        None,
                    );
                    stays
                }
            };
            list.push((name, value));
        }
        list.extend_from_slice(handles::fixed(preset));
        Geometry::Preset(preset, list)
    }

    /// The size an element in a column asks for: width and height. Those that
    /// work it out themselves are left to it.
    fn own_size(&self, block: &Block) -> (Option<f64>, Option<f64>) {
        let place = match block {
            Block::Icon(_) | Block::Audio(_) | Block::Curve(_) | Block::Polygon(_) => None,
            _ => block.place().filter(|p| !p.is_explicit()),
        };
        let of = |d: Option<crate::values::Dim>, whole: f64| {
            d.map(|d| d.resolve(whole)).filter(|v| *v > 0.0)
        };
        place.map_or((None, None), |p| {
            (
                of(p.width, self.design.size.width),
                of(p.height, self.design.size.height),
            )
        })
    }

    /// The part of its room an element takes that says how large it is: what
    /// is looked at stands in the middle, what is read at the left.
    fn own_frame(&mut self, block: &Block, room: Rect, path: &str) -> Rect {
        let (w, h) = self.own_size(block);
        for (key, own, there) in [("width", w, room.w), ("height", h, room.h)] {
            if own.is_some_and(|v| v > there + 1.0) {
                self.warn(
                    &format!("{path}/{key}"),
                    format!("there is room for {there:.0} points only"),
                    Some("give the element a place of its own with \"x\" and \"y\", or put less beside it"),
                );
            }
        }
        let (w, h) = (
            w.unwrap_or(room.w).min(room.w),
            h.unwrap_or(room.h).min(room.h),
        );
        let read = matches!(
            block,
            Block::Text(_) | Block::Table(_) | Block::Code(_) | Block::Status(_) | Block::Quote(_)
        );
        let align = match block {
            Block::Equation(e) => e.0.style.align,
            _ => None,
        };
        let x = match align {
            Some(Align::Left | Align::Justify) => 0.0,
            Some(Align::Right) => room.w - w,
            _ if read => 0.0,
            _ => (room.w - w) / 2.0,
        };
        Rect::new(room.x + x, room.y + (room.h - h) / 2.0, w, h)
    }

    /// How much room an element wants in a column of the given width.
    fn want(&mut self, block: &Block, width: f64) -> Want {
        let (w, h) = self.own_size(block);
        let want = self.usual_want(block, w.map_or(width, |w| w.min(width)));
        // One that is turned takes the height it has then.
        let turn = block.place().and_then(|p| p.rotate).unwrap_or(0.0);
        let turned = turn.is_finite() && turn != 0.0 && !stands_upright(block);
        let h = match (w, h) {
            (Some(w), Some(h)) if turned => {
                let (sin, cos) = turn.to_radians().sin_cos();
                Some(w.min(width) * sin.abs() + h * cos.abs())
            }
            _ => h,
        };
        match h {
            Some(h) => Want {
                min: h.min(want.min),
                pref: h,
                grows: false,
            },
            None => want,
        }
    }

    /// The same for one that does not say how high it is.
    fn usual_want(&mut self, block: &Block, width: f64) -> Want {
        let s = self.scale();
        match block {
            Block::Picture(p) => {
                let aspect = self.aspect(&p.src);
                let caption = if p.caption.is_empty() { 0.0 } else { 26.0 * s };
                Want {
                    min: 60.0 * s + caption,
                    pref: width / aspect.unwrap_or(1.6) + caption,
                    grows: false,
                }
            }
            Block::Video(e) => {
                let aspect = self.film_aspect(e);
                let caption = if e.caption.is_empty() { 0.0 } else { 26.0 * s };
                Want {
                    min: 60.0 * s + caption,
                    pref: width / aspect.unwrap_or(1.6) + caption,
                    grows: false,
                }
            }
            Block::Audio(e) => {
                let side = self.sound_side(e).min(width);
                Want {
                    min: side.min(24.0 * s),
                    pref: side,
                    grows: false,
                }
            }
            Block::Diagram(e) => {
                let h = self.diagram_height(e, width);
                Want {
                    min: h.min(120.0 * s),
                    pref: h,
                    grows: false,
                }
            }
            Block::Code(e) => {
                let (pref, min) = self.code_height(e, width);
                Want {
                    min,
                    pref,
                    grows: false,
                }
            }
            Block::Equation(e) => {
                let (pref, min) = self.equation_height(e, width);
                Want {
                    min,
                    pref,
                    grows: false,
                }
            }
            Block::Chart(_) => Want {
                min: 120.0 * s,
                pref: 260.0 * s,
                grows: true,
            },
            Block::Table(t) => {
                let h = self.table_height(t, width);
                Want {
                    min: h.min(60.0 * s),
                    pref: h,
                    grows: false,
                }
            }
            Block::Numbers(n) => {
                let (min, usual, need) = self.numbers_heights(n, width);
                Want {
                    min,
                    // Cards with long labels are taller than usual.
                    pref: usual.max(need),
                    grows: false,
                }
            }
            Block::Timeline(t) => {
                let h = self.timeline_height(&t.items, width);
                Want {
                    min: h.min(150.0 * s),
                    pref: h,
                    grows: false,
                }
            }
            Block::Status(st) => {
                let h = st.items.len() as f64 * 46.0 * s;
                Want {
                    min: h * 0.7,
                    pref: h,
                    grows: false,
                }
            }
            Block::Cards(_) | Block::Team(_) | Block::Columns(_) => Want {
                min: 120.0 * s,
                pref: 260.0 * s,
                grows: true,
            },
            Block::Quote(_) => Want {
                min: 80.0 * s,
                pref: 170.0 * s,
                grows: false,
            },
            Block::Text(e) => {
                // Without a height of its own a text box is as tall as its
                // text at this width.
                let h = match e.place.height {
                    Some(d) => d.resolve(self.design.size.height).max(1.0),
                    None => self.text_box_height(e, width).max(24.0 * s),
                };
                Want {
                    min: if e.place.height.is_some() {
                        h.min(40.0 * s)
                    } else {
                        h * MIN_SCALE
                    },
                    pref: h,
                    grows: false,
                }
            }
            Block::Shape(e) => {
                let h = e
                    .place
                    .height
                    .map_or(80.0 * s, |d| d.resolve(self.design.size.height));
                Want {
                    min: h.min(30.0 * s),
                    pref: h,
                    grows: false,
                }
            }
            Block::Icon(e) => {
                let side = self.icon_side(e).min(width);
                Want {
                    min: side.min(24.0 * s),
                    pref: side,
                    grows: false,
                }
            }
            Block::Curve(_) | Block::Polygon(_) => {
                let (w, h) = self.drawing_size(block, "");
                // Wider than the column, it is made smaller as a whole.
                let h = if w > width {
                    h * width / w.max(1.0e-9)
                } else {
                    h
                };
                Want {
                    min: h.min(30.0 * s),
                    pref: h,
                    grows: false,
                }
            }
            Block::Line(_)
            | Block::Group(_)
            | Block::Par(_)
            | Block::Heading(_)
            | Block::List(_)
            | Block::Enum(_) => Want {
                min: 0.0,
                pref: 0.0,
                grows: false,
            },
        }
    }

    /// Makes the shapes of one element in a frame.
    pub(crate) fn element(
        &mut self,
        block: &Block,
        frame: Rect,
        ink: Color,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        if !self.count_element(path) {
            return;
        }
        let before = out.len();
        // With a size of its own it does not fill the placeholder.
        let (frame, ph) = if self.own_size(block) == (None, None) {
            (frame, ph)
        } else {
            (self.own_frame(block, frame, path), None)
        };
        self.element_shapes(block, frame, ink, path, ph, out);
        // The name stands for one shape of the element: the one that chose
        // it, or the first.
        if let Some(place) = block.place().filter(|p| p.name.is_some())
            && !out[before..].iter().any(|s| s.named)
            && let Some(first) = out.get_mut(before)
        {
            let turn = first.rotate;
            Self::finish_place(first, place);
            first.rotate = turn;
        }
        let animate = match block {
            Block::Line(e) => Some(&e.animate),
            Block::Group(e) => Some(&e.animate),
            other => other.place().map(|p| &p.animate),
        };
        if let Some(flip) = block.place().and_then(|p| p.flip) {
            match block {
                Block::Shape(_)
                | Block::Curve(_)
                | Block::Polygon(_)
                | Block::Icon(_)
                | Block::Picture(_)
                | Block::Video(_) => {
                    for shape in &mut out[before..] {
                        crate::draw::mirror(shape, flip.ways());
                    }
                }
                _ => self.warn(
                    &format!("{path}/flip"),
                    "the element cannot be mirrored; it stays as it is",
                    Some("shapes, curves, polygons, icons, pictures, films and groups can"),
                ),
            }
        }
        if let Some(turn) = block
            .place()
            .and_then(|p| p.rotate)
            .filter(|r| r.is_finite() && *r != 0.0)
        {
            match block {
                Block::Table(_) | Block::Chart(_) => self.warn(
                    &format!("{path}/rotate"),
                    "PowerPoint cannot turn tables and charts; the element stands upright",
                    None,
                ),
                _ if stands_upright(block) => self.warn(
                    &format!("{path}/rotate"),
                    "an element of several parts cannot be turned; it stands upright",
                    None,
                ),
                // What an element consists of turns as one, a picture with
                // its caption for example.
                _ => {
                    for shape in &mut out[before..] {
                        shape.rotate = 0.0;
                    }
                    self.place_icons(out, before);
                    crate::draw::carry(&mut out[before..], turn, (false, false));
                }
            }
        }
        self.place_icons(out, before);
        if let Some(animate) = animate.filter(|a| !a.list.is_empty()) {
            self.animate_element(animate, before, out, path);
        }
        match block {
            Block::Video(e) => self.start_clip(e.playing.start, &mut out[before..]),
            Block::Audio(e) => self.start_clip(e.playing.start, &mut out[before..]),
            _ => {}
        }
    }

    /// Gives the shapes of an element the effects it asks for.
    fn animate_element(
        &mut self,
        animate: &crate::motion::Animate,
        before: usize,
        out: &mut [Shape],
        path: &str,
    ) {
        let at = format!("{path}/animate");
        if self.group_depth > 0 {
            self.error(
                &at,
                "an element inside a group cannot be animated by itself",
                Some("give \"animate\" to the group"),
            );
            return;
        }
        // What an element inside this one asked for stays as it is.
        let which: Vec<usize> = (before..out.len())
            .filter(|&i| out[i].effects.is_empty() && !out[i].unseen && out[i].rides.is_none())
            .collect();
        self.animate(animate, out, &which, &at);
    }

    /// The shapes of an element.
    fn element_shapes(
        &mut self,
        block: &Block,
        frame: Rect,
        ink: Color,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        if let Some(place) = block.place() {
            for (key, dim) in [("width", place.width), ("height", place.height)] {
                if dim.is_some_and(|d| d.resolve(1.0) <= 0.0) {
                    self.error(
                        &format!("{path}/{key}"),
                        format!("\"{key}\" must be more than zero"),
                        None,
                    );
                    return;
                }
            }
        }
        match block {
            Block::Text(e) => {
                let s = self.text_box(e, frame, ink, path);
                out.push(s);
            }
            Block::Shape(e) => {
                let s = self.shape_el(e, frame, ink, path);
                out.push(s);
            }
            Block::Line(e) => out.extend(self.line_el(e, ink, path)),
            Block::Curve(_) | Block::Polygon(_) => {
                let room = (!block.places_itself()).then_some(frame);
                out.extend(self.drawing(block, room, ink, path));
            }
            Block::Icon(e) => self.icon_el(e, frame, ink, path, out),
            Block::Group(e) => self.group_el(e, ink, path, out),
            Block::Picture(e) => self.picture(e, frame, path, ph, out),
            Block::Video(e) => self.video(e, frame, path, out),
            Block::Audio(e) => self.audio(e, frame, ink, path, out),
            Block::Table(e) => self.table(e, frame, ink, path, ph, out),
            Block::Chart(e) => self.chart(e, frame, ink, path, ph, out),
            Block::Diagram(e) => self.diagram(e, frame, ink, path, out),
            Block::Code(e) => self.code(e, frame, ink, path, out),
            Block::Equation(e) => self.equation(e, frame, ink, path, out),
            Block::Numbers(e) => {
                self.numbers(&e.items, e.cards, frame, ink, &format!("{path}/items"), out);
            }
            Block::Timeline(e) => {
                self.timeline(&e.items, frame, ink, &format!("{path}/items"), out)
            }
            Block::Status(e) => self.status(e, frame, ink, path, out),
            Block::Cards(e) => self.cards(e, frame, ink, path, out),
            Block::Team(e) => self.team(
                &e.items,
                e.columns,
                frame,
                ink,
                &format!("{path}/items"),
                out,
            ),
            Block::Quote(e) => self.quote(e, frame, ink, path, out),
            Block::Columns(e) => {
                if e.columns.is_empty() || e.columns.len() > 6 {
                    self.error(&format!("{path}/columns"), "there are 1 to 6 columns", None);
                    return;
                }
                let weights: Vec<f64> = (0..e.columns.len())
                    .map(|i| {
                        e.widths
                            .get(i)
                            .copied()
                            .filter(|w| w.is_finite() && *w > 0.0)
                            .unwrap_or(1.0)
                    })
                    .collect();
                let gap = e
                    .gap
                    .map_or(self.design.tokens.gap, |g| g.0.clamp(0.0, 400.0));
                for (i, (column, rect)) in e
                    .columns
                    .iter()
                    .zip(frame.split_columns(&weights, gap))
                    .enumerate()
                {
                    self.flow(
                        column,
                        rect,
                        None,
                        ink,
                        &TextStyle::default(),
                        &format!("{path}/columns/{i}"),
                        out,
                    );
                }
            }
            Block::Par(_) | Block::Heading(_) | Block::List(_) | Block::Enum(_) => {}
        }
    }

    /// Places an element that carries its own position.
    pub(crate) fn place_explicit(
        &mut self,
        block: &Block,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let s = self.scale();
        let content = self.design.content();
        if block.places_itself() {
            self.element(block, Rect::default(), ink, path, None, out);
            return;
        }
        let Some(place) = block.place() else {
            // Text placed among the free elements gets a box of its own.
            let text = TextBox {
                content: Content(vec![block.clone()]),
                ..TextBox::default()
            };
            let frame = Rect::new(content.x, content.y, content.w, 60.0 * s);
            if self.count_element(path) {
                let shape = self.text_box(&text, frame, ink, path);
                out.push(shape);
            }
            return;
        };
        let default = match block {
            Block::Text(_) => (content.w / 2.0, 80.0 * s),
            Block::Shape(_) => (160.0 * s, 100.0 * s),
            Block::Curve(_) | Block::Polygon(_) => self.drawing_size(block, path),
            Block::Icon(e) => {
                let side = self.icon_side(e);
                (side, side)
            }
            Block::Audio(e) => {
                let side = self.sound_side(e);
                (side, side)
            }
            Block::Video(e) => {
                let aspect = self.film_aspect(e).unwrap_or(1.6);
                let w = place.width.map(|d| d.resolve(self.design.size.width));
                let h = place.height.map(|d| d.resolve(self.design.size.height));
                match (w, h) {
                    (Some(w), None) => (w, w / aspect),
                    (None, Some(h)) => (h * aspect, h),
                    _ => (content.w / 2.0, content.w / 2.0 / aspect),
                }
            }
            Block::Picture(p) => {
                let aspect = self.aspect(&p.src).unwrap_or(1.5);
                let w = place.width.map(|d| d.resolve(self.design.size.width));
                let h = place.height.map(|d| d.resolve(self.design.size.height));
                match (w, h) {
                    (Some(w), None) => (w, w / aspect),
                    (None, Some(h)) => (h * aspect, h),
                    _ => (content.w / 2.0, content.w / 2.0 / aspect),
                }
            }
            _ => (content.w, self.want(block, content.w).pref),
        };
        let frame = self.placed(place, default, path);
        let before = out.len();
        self.element(block, frame, ink, path, None, out);
        // A line to an icon goes to its background, which is what is meant.
        if place.name.is_some()
            && out[before..].iter().filter(|s| s.rides.is_none()).count() > 1
            && let Some(named) = out[before..].iter().find(|s| s.named)
            && !matches!(block, Block::Icon(_))
        {
            let name = named.name.clone();
            self.composed.push(name);
        }
    }

    /// Lays content out from top to bottom in a region.
    ///
    /// Text that follows text shares one box. If `host` is given and the
    /// content starts with text, that text fills the placeholder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn flow(
        &mut self,
        content: &Content,
        region: Rect,
        host: Option<&PhDef>,
        ink: Color,
        style: &TextStyle,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        // The shapes of each entry, put in the order of the entries at the
        // end: what stands later lies on top and plays later.
        let mut made: Vec<Made> = Vec::new();
        self.flow_pieces(content, region, host, ink, style, path, &mut made);
        made.sort_by_key(|m| m.entry);
        let moved = made.windows(2).any(|w| w[0].before > w[1].before);
        for mut m in made {
            if moved {
                let first = self.effect_seq + 1;
                self.effect_seq += m.after - m.before;
                renumber(&mut m.shapes, m.before + 1, first);
            }
            out.append(&mut m.shapes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flow_pieces(
        &mut self,
        content: &Content,
        region: Rect,
        host: Option<&PhDef>,
        ink: Color,
        style: &TextStyle,
        path: &str,
        made: &mut Vec<Made>,
    ) {
        let mut segments: Vec<Segment> = Vec::new();
        for (i, block) in content.0.iter().enumerate() {
            if block.place().is_some_and(Place::is_explicit) || block.places_itself() {
                let before = self.effect_seq;
                let mut shapes = Vec::new();
                self.place_explicit(block, ink, &format!("{path}/{i}"), &mut shapes);
                made.push(Made {
                    entry: i,
                    shapes,
                    before,
                    after: self.effect_seq,
                });
            } else if block.is_text() {
                match segments.last_mut() {
                    Some(Segment::Text(blocks)) => blocks.push((block, i)),
                    _ => segments.push(Segment::Text(vec![(block, i)])),
                }
            } else {
                segments.push(Segment::Element(block, i));
            }
        }
        if segments.is_empty() {
            return;
        }
        let gap = 16.0 * self.scale();

        // Text segments become text first, so that they can be measured.
        let mut texts: Vec<Option<Text>> = Vec::new();
        let mut host_used = false;
        for seg in &segments {
            texts.push(match seg {
                Segment::Text(blocks) => {
                    let text = match host.filter(|h| !host_used && h.ph.kind == PhKind::Body) {
                        Some(h) => {
                            host_used = true;
                            self.ph_text(blocks, h, style, path)
                        }
                        None => {
                            let size = self.pt(18.0);
                            self.free_text(blocks, size, ink, style, path)
                        }
                    };
                    Some(text)
                }
                Segment::Element(..) => None,
            });
        }

        // What each segment wants.
        let gaps = gap * (segments.len() as f64 - 1.0);
        let room = (region.h - gaps).max(1.0);
        let mut wants: Vec<Want> = Vec::new();
        for (seg, text) in segments.iter().zip(&texts) {
            wants.push(match (seg, text) {
                (_, Some(t)) => {
                    let w = (region.w - t.insets[0] - t.insets[2]).max(1.0);
                    let h = measure(t, w, &self.fonts).height + t.insets[1] + t.insets[3];
                    Want {
                        min: h * MIN_SCALE,
                        pref: h,
                        grows: false,
                    }
                }
                (Segment::Element(b, _), None) => self.want(b, region.w),
                (Segment::Text(_), None) => Want {
                    min: 0.0,
                    pref: 0.0,
                    grows: false,
                },
            });
        }

        // Figures, cards, steps and tables are set larger where the slide has
        // room for it: small print in the middle of an empty slide reads
        // badly and looks lost.
        let zoom = self.room_to_grow(&segments, &wants, region.w, room, ink, path);
        if zoom > 1.0 {
            self.zoom = zoom;
            for (seg, want) in segments.iter().zip(&mut wants) {
                if let Segment::Element(b, _) = seg
                    && most_zoom(b).is_some()
                {
                    *want = self.want(b, region.w);
                }
            }
            self.zoom = 1.0;
        }

        // Share the height: everyone gets what they would like; whoever
        // grows takes the rest; if there is too little, all give in down to
        // their minimum, in proportion.
        let pref: f64 = wants.iter().map(|w| w.pref).sum();
        let min: f64 = wants.iter().map(|w| w.min).sum();
        let growers = wants.iter().filter(|w| w.grows).count();
        let heights: Vec<f64> = if pref <= room {
            let extra = if growers > 0 {
                (room - pref) / growers as f64
            } else {
                0.0
            };
            wants
                .iter()
                .map(|w| if w.grows { w.pref + extra } else { w.pref })
                .collect()
        } else if min <= room {
            let give = (pref - room) / (pref - min).max(1e-9);
            wants
                .iter()
                .map(|w| w.pref - (w.pref - w.min) * give)
                .collect()
        } else {
            self.warn(
                path,
                format!("the content needs at least {min:.0} points of height but the slide has {room:.0}"),
                Some("move part of it to another slide"),
            );
            wants.iter().map(|w| w.min * room / min.max(1e-9)).collect()
        };

        // A single element that does not fill the region sits in its middle,
        // but what is read line by line begins at the top.
        let used: f64 = heights.iter().sum::<f64>() + gaps;
        // Text starts at the top, as text does everywhere else.
        let lone_element = segments.len() == 1
            && matches!(segments[0], Segment::Element(b, _) if !matches!(b, Block::Text(_) | Block::Code(_) | Block::Equation(_) | Block::Table(_) | Block::Status(_)));
        let mut y = region.y
            + if lone_element {
                ((region.h - used) / 2.0).max(0.0)
            } else {
                0.0
            };

        let only_text = segments.len() == 1 && host_used;
        let mut host_used = false;
        for ((seg, text), height) in segments.iter().zip(texts).zip(heights) {
            let frame = Rect::new(region.x, y, region.w, height);
            y += height + gap;
            let before = self.effect_seq;
            let mut shapes = Vec::new();
            let out = &mut shapes;
            match (seg, text) {
                (Segment::Text(blocks), Some(mut text)) => {
                    let first = blocks.first().map_or(0, |b| b.1);
                    let seg_path = format!("{path}/{first}");
                    let ph = host.filter(|h| !host_used && h.ph.kind == PhKind::Body);
                    if let Some(h) = ph {
                        host_used = true;
                        // Alone in its placeholder the text keeps the
                        // placeholder's frame, so the slide follows the layout.
                        let keeps = only_text && region == h.frame;
                        let frame = if only_text { region } else { frame };
                        self.fit_text(&mut text, frame.w, frame.h, &seg_path);
                        let mut shape = self.text_shape(&h.name, frame, text, &seg_path);
                        if let ShapeKind::Text(t) = &mut shape.kind {
                            t.ph = Some(h.ph);
                            t.inherit_frame = keeps;
                        }
                        out.push(shape);
                    } else {
                        self.fit_text(&mut text, frame.w, frame.h, &seg_path);
                        out.push(self.text_shape("Text", frame, text, &seg_path));
                    }
                }
                (Segment::Element(block, i), _) => {
                    // A placeholder made for charts holds a chart and
                    // nothing else; likewise for tables and pictures.
                    let ph = host
                        .filter(|h| {
                            segments.len() == 1
                                && matches!(
                                    (h.ph.kind, block),
                                    (PhKind::Chart, Block::Chart(_))
                                        | (PhKind::Table, Block::Table(_))
                                        | (PhKind::Picture, Block::Picture(_))
                                )
                        })
                        .map(|h| h.ph);
                    self.zoom = most_zoom(block).map_or(1.0, |most| zoom.min(most));
                    self.element(block, frame, ink, &format!("{path}/{i}"), ph, out);
                    self.zoom = 1.0;
                }
                (Segment::Text(_), None) => {}
            }
            made.push(Made {
                entry: match seg {
                    Segment::Text(blocks) => blocks.first().map_or(0, |b| b.1),
                    Segment::Element(_, i) => *i,
                },
                shapes,
                before,
                after: self.effect_seq,
            });
        }
    }

    /// How much larger the elements of a region can be set so that all of it
    /// still fits: nothing is cut, no text is made smaller, no word broken.
    fn room_to_grow(
        &mut self,
        segments: &[Segment],
        wants: &[Want],
        width: f64,
        room: f64,
        ink: Color,
        path: &str,
    ) -> f64 {
        let growing: Vec<(&Block, usize, f64)> = segments
            .iter()
            .zip(0..)
            .filter_map(|(seg, at)| match seg {
                Segment::Element(b, _) => most_zoom(b).map(|most| (*b, at, most)),
                Segment::Text(_) => None,
            })
            .collect();
        // A chart or a picture beside them takes what is left over.
        let others = segments.len() - growing.len();
        let texts = segments
            .iter()
            .filter(|s| matches!(s, Segment::Text(_)))
            .count();
        if growing.is_empty() || others > texts || self.zoom > 1.0 || self.fit != Fit::Shrink {
            return 1.0;
        }
        let fixed: f64 = segments
            .iter()
            .zip(wants)
            .filter(|(s, _)| matches!(s, Segment::Text(_)))
            .map(|(_, w)| w.pref)
            .sum();
        let most = growing.iter().map(|g| g.2).fold(1.0, f64::max);
        let mut best = 1.0;
        let mut usual = None;
        for step in 0..=5 {
            let zoom = 1.0 + f64::from(step) * 0.1;
            if zoom > most + 1e-9 || self.spent() {
                break;
            }
            let squeezed = self.squeezed;
            let remarks = self.warnings.len() + self.errors.len();
            let found = self.trial(|b| {
                let mut heights = Vec::new();
                for (block, _, most) in &growing {
                    b.zoom = zoom.min(*most);
                    let want = b.want(block, width);
                    // What takes all the room it gets says how much it needs
                    // by making its text smaller.
                    let height = if want.grows { want.min } else { want.pref };
                    heights.push((height, want.grows));
                }
                let sum: f64 = fixed + heights.iter().map(|h| h.0).sum::<f64>();
                let growers = heights.iter().filter(|h| h.1).count().max(1) as f64;
                // What does not even fit in height needs no closer look.
                if sum <= room {
                    for ((block, _, most), (pref, grows)) in growing.iter().zip(&heights) {
                        // A diagram is one drawing: it fits if its height does.
                        if matches!(block, Block::Diagram(_)) {
                            continue;
                        }
                        b.zoom = zoom.min(*most);
                        let more = if *grows { (room - sum) / growers } else { 0.0 };
                        let frame = Rect::new(0.0, 0.0, width, pref + more);
                        let mut shapes = Vec::new();
                        let seq = b.effect_seq;
                        b.element_shapes(block, frame, ink, path, None, &mut shapes);
                        b.effect_seq = seq;
                    }
                }
                let more = b.warnings.len() + b.errors.len() - remarks;
                (sum <= room && b.squeezed == squeezed).then_some(more)
            });
            self.zoom = 1.0;
            self.squeezed = squeezed;
            // What is worth a remark in the usual size as well, such as a
            // table without a header, has nothing to do with the size.
            match (found, usual) {
                (Some(remarks), None) => usual = Some(remarks),
                (Some(remarks), Some(before)) if remarks == before => best = zoom,
                _ => break,
            }
        }
        best
    }

    // ----- slides -----

    fn title_shape(&mut self, inline: &Inline, def: &PhDef, path: &str) -> Shape {
        let level = def.level(0).clone();
        let para = self.para(inline, &level, &TextStyle::default(), path);
        let mut text = Text {
            paras: vec![para],
            insets: def.insets,
            base_insets: Some(def.insets),
            anchor: def.anchor,
            base_anchor: Some(def.anchor),
            fit: self.fit,
            columns: 1,
            wrap: true,
        };
        self.fit_text(&mut text, def.frame.w, def.frame.h, path);
        let mut shape = self.text_shape(&def.name, def.frame, text, path);
        if let ShapeKind::Text(t) = &mut shape.kind {
            t.ph = Some(def.ph);
            t.inherit_frame = true;
        }
        shape
    }

    /// The title of a slide whose layout has no place for one, kept above
    /// the slide.
    fn unseen_title(&mut self, inline: &Inline, path: &str) -> Shape {
        let design = self.design;
        let level = design
            .layouts
            .iter()
            .find_map(|l| l.first(&[PhKind::Title]))
            .map_or_else(|| design.other.clone(), |def| def.level(0).clone());
        let para = self.para(inline, &level, &TextStyle::default(), path);
        // The text stands on the bottom edge of its box: a long title
        // grows upwards, away from the slide, and never into it.
        let text = Text {
            paras: vec![para],
            insets: [0.0; 4],
            anchor: VAlign::Bottom,
            fit: Fit::Report,
            ..Text::empty()
        };
        let height = 60.0 * self.scale();
        let frame = Rect::new(
            design.tokens.margin,
            -height - 20.0 * self.scale(),
            (design.size.width - 2.0 * design.tokens.margin).max(100.0),
            height,
        );
        let mut shape = self.text_shape("Title", frame, text, path);
        if let ShapeKind::Text(t) = &mut shape.kind {
            t.ph = Some(scene::Ph {
                kind: PhKind::Title,
                idx: 0,
                bare: false,
            });
            t.inherit_frame = false;
        }
        shape.unseen = true;
        shape
    }

    pub(crate) fn infer(slide: &Slide, index: usize) -> Layout {
        if slide.layout != Layout::Auto {
            return slide.layout;
        }
        let has_body = !slide.content.is_empty() || !slide.bullets.is_empty();
        if slide.quote.is_some() {
            Layout::Quote
        } else if slide.chart.is_some() {
            Layout::Chart
        } else if slide.diagram.is_some() || slide.code.is_some() || slide.equation.is_some() {
            Layout::Text
        } else if slide.table.is_some() {
            Layout::Table
        } else if !slide.numbers.is_empty() {
            Layout::Numbers
        } else if !slide.timeline.is_empty() {
            Layout::Timeline
        } else if !slide.team.is_empty() {
            Layout::Team
        } else if !slide.left_title.is_empty() || !slide.right_title.is_empty() {
            Layout::Comparison
        } else if !slide.left.is_empty() || !slide.right.is_empty() {
            Layout::TwoColumns
        } else if slide.picture.is_some() {
            Layout::Picture
        } else if has_body {
            Layout::Text
        } else if index == 0
            && !slide.title.is_empty()
            // What is drawn freely needs the room that a title slide fills.
            && (slide.elements.is_empty() || !slide.subtitle.is_empty())
        {
            Layout::Title
        } else if !slide.subtitle.is_empty() {
            Layout::Section
        } else if slide.title.is_empty() {
            Layout::Blank
        } else {
            Layout::TitleOnly
        }
    }

    /// One thing somebody says: its text, who and when.
    fn remark(
        &mut self,
        text: &str,
        author: Option<&str>,
        initials: Option<&str>,
        date: Option<&str>,
        path: &str,
    ) -> Option<Remark> {
        let mut ok = true;
        self.comments += 1;
        if self.comments > self.limits.max_comments {
            self.stop(
                path,
                format!(
                    "the presentation has more than {} comments and answers",
                    self.limits.max_comments
                ),
            );
            return None;
        }
        // What cannot stand in XML is left out; a comment is plain text.
        // Every way to end a line is one line end.
        let text: String = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        let text = text.trim();
        if text.is_empty() {
            self.error(&format!("{path}/comment"), "the comment says nothing", None);
            ok = false;
        } else if text.len() > MAX_COMMENT_BYTES {
            self.error(
                &format!("{path}/comment"),
                format!("the comment is longer than {MAX_COMMENT_BYTES} bytes"),
                Some("say it shorter, or in several comments"),
            );
            ok = false;
        }
        for (key, given, most) in [("author", author, 255), ("initials", initials, 9)] {
            if given.is_some_and(|t| !signs(t.trim(), most)) {
                self.error(
                    &format!("{path}/{key}"),
                    format!("this has 1 to {most} characters on one line"),
                    None,
                );
                ok = false;
            }
        }
        let date = match date {
            Some(given) => {
                let read = moment(given);
                if read.is_none() {
                    self.error(
                        &format!("{path}/date"),
                        "this is not a date a comment can have",
                        Some("write \"2026-01-31\" or \"2026-01-31T12:00:00Z\", from the year 1900 on"),
                    );
                    ok = false;
                }
                read
            }
            None => self.signed.clone(),
        };
        if !ok {
            return None;
        }
        let author = author
            .map(|a| a.trim().to_owned())
            .or_else(|| self.signer.clone())
            .unwrap_or_else(|| "Author".to_owned());
        let initials = initials
            .map(|i| i.trim().to_owned())
            .unwrap_or_else(|| initials_of(&author));
        Some(Remark {
            text: text.to_owned(),
            author,
            initials,
            date,
        })
    }

    /// The comments of a slide. Without a place of their own their marks
    /// stand one under the other at the top left, below the `taken` marks
    /// that stand there already.
    pub(crate) fn comments_of(
        &mut self,
        comments: &[Comment],
        taken: usize,
        path: &str,
    ) -> Vec<scene::Comment> {
        let size = self.design.size;
        let mut out = Vec::new();
        let mut unplaced = taken;
        for (i, Comment(c)) in comments.iter().enumerate() {
            if self.stopped {
                break;
            }
            let at = format!("{path}/{i}");
            if c.replies.len() > MAX_REPLIES {
                self.error(
                    &format!("{at}/replies"),
                    format!("a comment has up to {MAX_REPLIES} answers"),
                    None,
                );
                continue;
            }
            let remark = self.remark(
                &c.comment,
                c.author.as_deref(),
                c.initials.as_deref(),
                c.date.as_deref(),
                &at,
            );
            let mut replies = Vec::new();
            let mut whole = remark.is_some();
            for (k, r) in c.replies.iter().enumerate() {
                match self.remark(
                    &r.comment,
                    r.author.as_deref(),
                    r.initials.as_deref(),
                    r.date.as_deref(),
                    &format!("{at}/replies/{k}"),
                ) {
                    Some(r) => replies.push(r),
                    None => whole = false,
                }
            }
            let Some(remark) = remark.filter(|_| whole) else {
                continue;
            };
            if self.newer_comments
                && std::iter::once(&remark)
                    .chain(&replies)
                    .any(|r| r.date.is_none())
            {
                self.error(
                    &at,
                    "a comment in the form PowerPoint writes since 2021 says when it was written, and so do its answers",
                    Some("give it a \"date\", or \"info\" one that holds for all"),
                );
                continue;
            }
            let step = 20.0 * unplaced.min(20) as f64;
            if c.x.is_none() && c.y.is_none() {
                unplaced += 1;
            }
            let x = c.x.map_or(10.0, |d| d.resolve(size.width));
            let y = c.y.map_or(10.0 + step, |d| d.resolve(size.height));
            let inside = |v: f64, most: f64| {
                if v.is_finite() {
                    v.clamp(0.0, most)
                } else {
                    0.0
                }
            };
            out.push(scene::Comment {
                remark,
                at: (inside(x, size.width), inside(y, size.height)),
                placed: c.x.is_some() || c.y.is_some(),
                replies,
                settled: c.settled,
            });
        }
        out
    }

    /// Speaker notes as text, if there are any.
    pub(crate) fn notes_text(&mut self, notes: &Content, path: &str) -> Option<Text> {
        if notes.is_empty() {
            return None;
        }
        let blocks: Vec<(&Block, usize)> = notes.0.iter().zip(0..).collect();
        let mut level = self.design.other.clone();
        level.chars.size = 12.0;
        let mut paras = Vec::new();
        self.paragraphs(
            &blocks,
            std::slice::from_ref(&level),
            &TextStyle::default(),
            path,
            &mut paras,
        );
        Some(Text {
            paras,
            insets: [0.0; 4],
            fit: Fit::Report,
            ..Text::empty()
        })
    }

    /// The slide master with this name or number; the first one if there is
    /// none, which is an error.
    fn master_named(&mut self, name: &str, path: &str) -> usize {
        let wanted = name.trim().to_lowercase();
        let masters: Vec<&Design> = self.main.masters().collect();
        let found = masters
            .iter()
            .position(|d| d.name.trim().to_lowercase() == wanted)
            .or_else(|| {
                let n = wanted.parse::<usize>().ok()?;
                masters.iter().position(|d| d.place == n)
            });
        if let Some(found) = found {
            return found;
        }
        let names: Vec<String> = masters
            .iter()
            .take(30)
            .map(|d| {
                let name: String = d.name.chars().take(60).collect();
                format!("{} \"{name}\"", d.place)
            })
            .collect();
        let number = wanted.parse::<usize>().ok();
        let why = self.main.unusable.iter().find(|(n, _)| Some(*n) == number);
        if let Some((n, why)) = why {
            let message = format!("slide master {n} cannot be used: {why}");
            let hint = format!("there is: {}", names.join(", "));
            self.error(path, message, Some(&hint));
            return 0;
        }
        let short: String = name.chars().take(80).collect();
        self.error(
            path,
            format!("there is no slide master named \"{short}\""),
            Some(&format!("there is: {}", names.join(", "))),
        );
        0
    }

    /// Lays out one slide.
    pub fn slide(
        &mut self,
        slide: &Slide,
        index: usize,
        footer: &crate::model::Footer,
    ) -> SceneSlide {
        let path = self
            .slide_path
            .take()
            .unwrap_or_else(|| format!("/slides/{index}"));
        self.current = index;
        self.icons_in_text = true;
        self.drawn_shapes = 0;
        let mut kind = Self::infer(slide, index);
        let mut master = match &slide.master {
            Some(name) => self.master_named(name, &format!("{path}/master")),
            None => self.usual,
        };
        let layout_name = slide.layout_name.as_deref().map(str::trim);
        let wanted = layout_name.map(str::to_lowercase).unwrap_or_default();
        let named = |d: &Design| {
            d.layouts
                .iter()
                .position(|l| l.name.trim().to_lowercase() == wanted)
        };
        // A layout is looked for in the other masters too, unless the slide
        // says which one it is in.
        if layout_name.is_some()
            && slide.master.is_none()
            && named(self.main.master(master)).is_none()
            && let Some(other) = self.main.masters().position(|d| named(d).is_some())
        {
            master = other;
        }
        let design = self.main.master(master);
        self.design = design;
        self.master = master;
        self.fonts = design.fonts();
        let mut layout = design.layout(kind);
        if let Some(name) = layout_name {
            match named(design) {
                Some(found) => {
                    layout = found;
                    // The layout says what the slide is for, unless the
                    // slide says so itself.
                    if slide.layout == Layout::Auto {
                        kind = design.layouts[found].kind;
                    }
                }
                None => {
                    let names: Vec<&str> = self
                        .main
                        .masters()
                        .filter(|d| slide.master.is_none() || std::ptr::eq(*d, design))
                        .flat_map(|d| d.layouts.iter())
                        .map(|l| l.name.as_str())
                        .collect();
                    let hint = crate::decode::closest(name, names.iter().copied()).map_or_else(
                        || {
                            format!(
                                "the layouts are: {}",
                                names
                                    .iter()
                                    .take(30)
                                    .copied()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        },
                        |c| format!("did you mean \"{c}\"?"),
                    );
                    let short: String = name.chars().take(80).collect();
                    self.error(
                        &format!("{path}/layout_name"),
                        format!("there is no layout named \"{short}\""),
                        Some(&hint),
                    );
                }
            }
        }
        // A slide may be dark among light ones. A layout with a colour of its
        // own, such as a section, keeps it.
        let usual = design.of_layout(layout);
        let given = slide.background.as_ref().map(fill_of);
        let wants = match slide.tone {
            // A background on which the usual text cannot be read asks for
            // the other one.
            crate::model::Tone::Auto => usual.dark != asks_to_turn(usual, given.as_ref()),
            crate::model::Tone::Light => false,
            crate::model::Tone::Dark => true,
        };
        let follows = usual.layouts[layout].background.is_none_or(|b| {
            matches!(
                b.base,
                kheru_ooxml::color::ColorBase::Scheme(SchemeColor::Bg1 | SchemeColor::Bg2)
            )
        });
        let turned = wants != usual.dark && follows && usual.turns();
        // Its own colour may already be what was asked for.
        let own = luminance(usual.rgb(&usual.background(layout))) < 0.2;
        if slide.tone != crate::model::Tone::Auto && !turned && own != wants {
            self.warn(
                &format!("{path}/tone"),
                "this layout has colours of its own, which do not turn around",
                Some("use \"background\", or another layout"),
            );
        }
        let design = design.of_slide(layout, turned);
        // The colour given stays the same when the colours turn around.
        let given = match given {
            Some(mut fill) if turned => {
                match &mut fill {
                    Fill::Solid(c) => *c = same_color(usual, design, *c),
                    Fill::Gradient(g) => {
                        for stop in &mut g.stops {
                            stop.1 = same_color(usual, design, stop.1);
                        }
                    }
                    _ => {}
                }
                Some(fill)
            }
            other => other,
        };
        let background = given.clone();
        self.design = design;
        let def: &LayoutDef = &design.layouts[layout];
        let ink = def.ink;
        let photo = slide.background_picture.is_some();
        let shade = slide
            .background_picture
            .as_ref()
            .map_or(0.0, |b| b.0.shade.unwrap_or(SHADE));
        // Where a picture fills the slide, the panel of the title slide
        // would only hide it, and a logo under the veil would be a pale one.
        let hides = photo && (shade > 0.0 || def.part.is_none() && kind == Layout::Title);
        let given = match &given {
            Some(Fill::Solid(c)) => Some(*c),
            // Of a gradient the place where the text reads worst.
            Some(Fill::Gradient(g)) => {
                let on = |c: &Color| contrast(design.rgb(c), design.rgb(&ink));
                let stops = g.stops.iter().map(|s| s.1);
                stops.min_by(|a, b| on(a).total_cmp(&on(b)))
            }
            _ => None,
        };
        if slide.tone != crate::model::Tone::Auto
            && let Some(c) = &given
            && contrast(design.rgb(c), design.rgb(&ink)) < 3.0
        {
            self.warn(
                &format!("{path}/tone"),
                "the colour given as \"background\" does not go with this tone",
                Some("leave one of the two out"),
            );
        }
        // What the veil, or the slide, is coloured with.
        let cover = given.unwrap_or_else(|| design.background(layout));
        self.ground = if photo {
            // The picture shines through a little, at worst in the colour of
            // the text.
            let back = design.rgb(&cover);
            let far = if luminance(back) < 0.2 {
                [255; 3]
            } else {
                [0; 3]
            };
            Some(design.rgb_over(&cover.with_alpha(shade.clamp(0.7, 1.0)), far))
        } else {
            given.map(|c| design.rgb_over(&c, design.slot(SchemeColor::Bg1)))
        };
        let mut shapes: Vec<Shape> = Vec::new();
        let s = self.scale();
        let (first_error, first_warning) = (self.errors.len(), self.warnings.len());

        // Fields that the chosen layout does not show are a mistake worth telling.
        let unused = |name: &str, present: bool, kinds: &[Layout], b: &mut Self| {
            if present && !kinds.contains(&kind) {
                b.warn(
                    &format!("{path}/{name}"),
                    format!(
                        "\"{name}\" is not shown by the layout \"{}\"",
                        kind.as_str()
                    ),
                    Some(&format!(
                        "it belongs to: {}",
                        kinds
                            .iter()
                            .map(|k| k.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                );
            }
        };
        unused(
            "left",
            !slide.left.is_empty(),
            &[Layout::TwoColumns, Layout::Comparison],
            self,
        );
        unused(
            "right",
            !slide.right.is_empty(),
            &[Layout::TwoColumns, Layout::Comparison],
            self,
        );
        unused(
            "left_title",
            !slide.left_title.is_empty(),
            &[Layout::Comparison, Layout::TwoColumns],
            self,
        );
        unused(
            "right_title",
            !slide.right_title.is_empty(),
            &[Layout::Comparison, Layout::TwoColumns],
            self,
        );
        unused(
            "subtitle",
            !slide.subtitle.is_empty(),
            &[
                Layout::Title,
                Layout::Section,
                Layout::Statement,
                Layout::Closing,
            ],
            self,
        );
        unused("quote", slide.quote.is_some(), &[Layout::Quote], self);
        unused(
            "picture",
            slide.picture.is_some(),
            &[Layout::Picture, Layout::Title],
            self,
        );
        const MAIN: [Layout; 8] = [
            Layout::Text,
            Layout::Chart,
            Layout::Table,
            Layout::Numbers,
            Layout::Timeline,
            Layout::Team,
            Layout::TitleOnly,
            Layout::Blank,
        ];
        for (name, present) in [
            ("chart", slide.chart.is_some()),
            ("diagram", slide.diagram.is_some()),
            ("code", slide.code.is_some()),
            ("equation", slide.equation.is_some()),
            ("table", slide.table.is_some()),
            ("numbers", !slide.numbers.is_empty()),
            ("timeline", !slide.timeline.is_empty()),
            ("team", !slide.team.is_empty()),
        ] {
            unused(name, present, &MAIN, self);
        }
        if kind == Layout::Quote {
            for (name, present) in [
                ("content", !slide.content.is_empty()),
                ("bullets", !slide.bullets.is_empty()),
            ] {
                if present {
                    self.warn(
                        &format!("{path}/{name}"),
                        format!("\"{name}\" is not shown by the layout \"quote\""),
                        Some("put it on a slide of its own, or the quote into \"content\""),
                    );
                }
            }
        }
        if !slide.takeaway.is_empty()
            && matches!(
                kind,
                Layout::Title
                    | Layout::Section
                    | Layout::Statement
                    | Layout::Closing
                    | Layout::Blank
            )
        {
            self.warn(
                &format!("{path}/takeaway"),
                format!(
                    "\"takeaway\" is not shown by the layout \"{}\"",
                    kind.as_str()
                ),
                Some("it belongs to slides with a body, such as content, two_columns or chart"),
            );
        }

        // The title.
        let title_def = def.first(&[PhKind::Title, PhKind::CenterTitle]);
        // Spaces alone are no title.
        let titled = !slide.title.to_plain().trim().is_empty();
        match title_def {
            Some(t) if titled => {
                let shape = self.title_shape(&slide.title, t, &format!("{path}/title"));
                shapes.push(shape);
            }
            Some(_) => self.warn(
                &path,
                "the slide has no title",
                Some("a title helps people who use a screen reader, and names the slide in the outline"),
            ),
            // A layout without a place for a title: the title is written
            // above the slide, where it is not seen but still read out.
            None if titled => {
                let shape = self.unseen_title(&slide.title, &format!("{path}/title"));
                shapes.push(shape);
            }
            None => self.warn(
                &path,
                "the slide has no title",
                Some("give a title: on a slide without a place for it, it is not shown, but a screen reader and the outline name the slide by it"),
            ),
        }

        // The body: everything the slide holds, in the order of reading.
        let mut body: Vec<Block> = slide.content.0.clone();
        if !slide.bullets.is_empty() {
            body.push(Block::List(crate::model::List {
                items: slide.bullets.clone(),
                ..crate::model::List::default()
            }));
        }
        let mut main: Vec<Block> = Vec::new();
        if let Some(c) = &slide.chart {
            main.push(Block::Chart(Box::new(c.clone())));
        }
        if let Some(d) = &slide.diagram {
            main.push(Block::Diagram(Box::new(d.0.clone())));
        }
        if let Some(c) = &slide.code {
            main.push(Block::Code(Box::new(c.0.clone())));
        }
        if let Some(e) = &slide.equation {
            main.push(Block::Equation(Box::new(e.0.clone())));
        }
        if let Some(t) = &slide.table {
            main.push(Block::Table(Box::new(t.clone())));
        }
        if !slide.numbers.is_empty() {
            main.push(Block::Numbers(Box::new(crate::model::Numbers {
                items: slide.numbers.clone(),
                ..crate::model::Numbers::default()
            })));
        }
        if !slide.timeline.is_empty() {
            main.push(Block::Timeline(Box::new(crate::model::Timeline {
                items: slide.timeline.clone(),
                ..crate::model::Timeline::default()
            })));
        }
        if !slide.team.is_empty() {
            main.push(Block::Team(Box::new(crate::model::Team {
                items: slide.team.clone(),
                ..crate::model::Team::default()
            })));
        }

        // The region for content: the body placeholder, or what the master
        // leaves between title and footer.
        let bodies = def.bodies();
        let mut region = bodies.first().map_or(design.content(), |b| b.frame);
        if bodies.is_empty()
            && titled
            && let Some(ShapeKind::Text(t)) = title_def.and(shapes.last()).map(|s| &s.kind)
        {
            let words = crate::check::words(&t.text, shapes[shapes.len() - 1].frame, design);
            region = beside(region, words, design.tokens.gap / 2.0);
        }
        let style = TextStyle::default();

        // What stands below the body keeps off a picture that fills a side.
        let mut full = design.content();
        if kind == Layout::Picture
            && let Some(picture) = def.first(&[PhKind::Picture]).map(|p| p.frame)
            && picture.bottom() > full.bottom() - 70.0 * s
            && picture.y < full.bottom()
        {
            let (before, after) = (picture.x - full.x, full.right() - picture.right());
            if before.max(after) > full.w * 0.2 && before.max(after) < full.w {
                full = if before >= after {
                    Rect::new(full.x, full.y, before - design.tokens.gap, full.h)
                } else {
                    Rect::new(
                        picture.right() + design.tokens.gap,
                        full.y,
                        after - design.tokens.gap,
                        full.h,
                    )
                };
            }
        }

        // Where the figures come from stands at the very bottom.
        let mut origin: Option<Shape> = None;
        let mut foot = design.content().bottom();
        let mut bottom: Option<f64> = None;
        let bare = matches!(
            kind,
            Layout::Title | Layout::Section | Layout::Statement | Layout::Closing | Layout::Blank
        );
        if !slide.source.is_empty() {
            let p = format!("{path}/source");
            if bare {
                self.warn(
                    &p,
                    format!(
                        "\"source\" is not shown by the layout \"{}\"",
                        kind.as_str()
                    ),
                    Some("it belongs to slides with a body, such as content, two_columns or chart"),
                );
            } else {
                let h = 18.0 * s;
                let at = Rect::new(full.x, full.bottom() - h, full.w, h);
                let size = self.pt(10.5);
                let mut quiet = ink.with_alpha(0.65);
                if def.part.is_some() {
                    quiet = ink;
                }
                let para = self.line(&slide.source, size, false, quiet, Align::Left, &p);
                let mut text = Text {
                    paras: vec![para],
                    insets: [0.0; 4],
                    anchor: VAlign::Bottom,
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, at.w, at.h, &p);
                origin = Some(self.text_shape("Source", at, text, &p));
                foot = at.y - 6.0 * s;
                region.h = (foot - region.y).min(region.h).max(40.0);
                bottom = Some(foot);
            }
        }

        // A takeaway takes a band at the bottom of the region. It is read
        // after the body, so it is added after it.
        let mut takeaway: Vec<Shape> = Vec::new();
        if !slide.takeaway.is_empty() && !bare {
            let h = 44.0 * s;
            let band = Rect::new(full.x, foot - h, full.w, h);
            let group = self.group();
            let mut bg = Shape::block(
                "Takeaway",
                band,
                rounded(band, design.tokens.radius),
                Color::scheme(SchemeColor::Accent(1)).with_alpha(0.1),
            );
            bg.part_of = Some(group);
            let size = self.pt(16.0);
            let para = self.line(
                &slide.takeaway,
                size,
                true,
                ink,
                Align::Left,
                &format!("{path}/takeaway"),
            );
            let mut text = Text {
                paras: vec![para],
                insets: [16.0 * s, 0.0, 16.0 * s, 0.0],
                anchor: VAlign::Middle,
                fit: self.fit,
                ..Text::empty()
            };
            self.fit_text(&mut text, band.w, band.h, &format!("{path}/takeaway"));
            let mut label =
                self.text_shape("Takeaway text", band, text, &format!("{path}/takeaway"));
            label.part_of = Some(group);
            takeaway.push(bg);
            takeaway.push(label);
            region.h = (band.y - 14.0 * s - region.y).max(40.0);
            bottom = Some(band.y - 14.0 * s);
        }
        // Placeholders end above the takeaway, if there is one.
        let shrink = |frame: Rect| match bottom {
            Some(b) => Rect::new(
                frame.x,
                frame.y,
                frame.w,
                (b - frame.y).min(frame.h).max(20.0),
            ),
            None => frame,
        };

        match kind {
            Layout::Title | Layout::Section | Layout::Statement | Layout::Closing => {
                let sub = def
                    .first(&[PhKind::SubTitle])
                    .or_else(|| bodies.first().copied());
                // A picture fills the coloured area of the title slide. In a
                // template it goes where the layout has a place for one.
                if let Some(p) = slide.picture.as_ref().filter(|_| kind == Layout::Title) {
                    let at = format!("{path}/picture");
                    let place = def.first(&[PhKind::Picture]);
                    let panel = def
                        .decor
                        .iter()
                        .find(|d| def.part.is_none() && d.name == "Panel");
                    match place.map(|p| p.frame).or(panel.map(|d| d.frame)) {
                        Some(frame) => {
                            let mut p = p.clone();
                            if fills(&p) {
                                p.fit = crate::model::PictureFit::Cover;
                            }
                            self.element(
                                &Block::Picture(Box::new(p)),
                                frame,
                                ink,
                                &at,
                                place.map(|p| p.ph),
                                &mut shapes,
                            );
                        }
                        None => self.warn(
                            &at,
                            "the title layout of the template has no place for a picture",
                            Some("put it into \"elements\" with a place of its own"),
                        ),
                    }
                }
                let mut lines: Vec<Block> = Vec::new();
                if !slide.subtitle.is_empty() {
                    lines.push(Block::Par(crate::model::Par {
                        text: slide.subtitle.clone(),
                        ..crate::model::Par::default()
                    }));
                }
                lines.extend(body.iter().filter(|b| b.is_text()).cloned());
                if let Some(sub) = sub
                    && !lines.is_empty()
                {
                    let blocks: Vec<(&Block, usize)> = lines.iter().zip(0..).collect();
                    let p = format!("{path}/subtitle");
                    let mut text = self.ph_text(&blocks, sub, &style, &p);
                    self.fit_text(&mut text, sub.frame.w, sub.frame.h, &p);
                    let mut shape = self.text_shape(&sub.name, sub.frame, text, &p);
                    if let ShapeKind::Text(t) = &mut shape.kind {
                        t.ph = Some(sub.ph);
                        t.inherit_frame = true;
                    }
                    shapes.push(shape);
                }
                for (i, b) in body.iter().enumerate().filter(|(_, b)| !b.is_text()) {
                    self.place_explicit(b, ink, &format!("{path}/content/{i}"), &mut shapes);
                }
            }
            Layout::TwoColumns | Layout::Comparison => {
                let text_bodies: Vec<&PhDef> = bodies
                    .iter()
                    .copied()
                    .filter(|b| b.ph.kind == PhKind::Body)
                    .collect();
                // A comparison has a heading above each column.
                let (heads, cols): (Vec<&PhDef>, Vec<&PhDef>) =
                    if kind == Layout::Comparison && text_bodies.len() >= 4 {
                        (
                            vec![text_bodies[0], text_bodies[1]],
                            vec![text_bodies[2], text_bodies[3]],
                        )
                    } else {
                        (Vec::new(), text_bodies.iter().copied().take(2).collect())
                    };
                let frames: Vec<Rect> = if cols.len() == 2 {
                    cols.iter().map(|c| shrink(c.frame)).collect()
                } else {
                    region.columns(2, design.tokens.gap)
                };
                let sides = [
                    (&slide.left, &slide.left_title, "left"),
                    (&slide.right, &slide.right_title, "right"),
                ];
                for (i, (content, heading, name)) in sides.iter().enumerate() {
                    let mut frame = frames[i];
                    if !heading.is_empty() {
                        let p = format!("{path}/{name}_title");
                        if let Some(h) = heads.get(i) {
                            let blocks = [Block::Par(crate::model::Par {
                                text: (*heading).clone(),
                                ..crate::model::Par::default()
                            })];
                            let refs: Vec<(&Block, usize)> = blocks.iter().zip(0..).collect();
                            let mut text = self.ph_text(&refs, h, &style, &p);
                            if def.part.is_none() {
                                recolor(&mut text, self.accent_on(ink));
                            }
                            self.fit_text(&mut text, h.frame.w, h.frame.h, &p);
                            let mut shape = self.text_shape(&h.name, h.frame, text, &p);
                            if let ShapeKind::Text(t) = &mut shape.kind {
                                t.ph = Some(h.ph);
                                t.inherit_frame = true;
                            }
                            shapes.push(shape);
                        } else {
                            let size = self.pt(16.0);
                            let para = self.line(
                                heading,
                                size,
                                true,
                                self.accent_on(ink),
                                Align::Left,
                                &p,
                            );
                            let head = Rect::new(frame.x, frame.y, frame.w, 30.0 * s);
                            shapes.push(self.label(
                                "Heading",
                                head,
                                vec![para],
                                VAlign::Bottom,
                                &p,
                            ));
                            frame = Rect::new(
                                frame.x,
                                frame.y + 38.0 * s,
                                frame.w,
                                (frame.h - 38.0 * s).max(20.0),
                            );
                        }
                    }
                    self.flow(
                        content,
                        frame,
                        cols.get(i).copied(),
                        ink,
                        &style,
                        &format!("{path}/{name}"),
                        &mut shapes,
                    );
                }
                if !body.is_empty() {
                    self.warn(
                        &format!("{path}/content"),
                        "\"content\" is not shown by this layout",
                        Some("use \"left\" and \"right\""),
                    );
                }
            }
            Layout::Picture => {
                let pic_def = def.first(&[PhKind::Picture]);
                let text_def = bodies.iter().copied().find(|b| b.ph.kind == PhKind::Body);
                let text_frame = text_def.map_or_else(
                    || region.columns(2, design.tokens.gap)[0],
                    |b| shrink(b.frame),
                );
                let pic_frame =
                    pic_def.map_or_else(|| region.columns(2, design.tokens.gap)[1], |p| p.frame);
                let content = Content(body.clone());
                self.flow(
                    &content,
                    text_frame,
                    text_def,
                    ink,
                    &style,
                    &format!("{path}/content"),
                    &mut shapes,
                );
                match &slide.picture {
                    Some(p) => {
                        let mut p = p.clone();
                        // In its placeholder a picture fills the frame.
                        if pic_def.is_some() && fills(&p) {
                            p.fit = crate::model::PictureFit::Cover;
                        }
                        let block = Block::Picture(Box::new(p));
                        self.element(
                            &block,
                            pic_frame,
                            ink,
                            &format!("{path}/picture"),
                            pic_def.map(|d| d.ph),
                            &mut shapes,
                        );
                    }
                    None => self.warn(&path, "the picture layout has no \"picture\"", None),
                }
            }
            Layout::Quote => {
                if let Some(q) = &slide.quote {
                    let text_bodies: Vec<&PhDef> = bodies
                        .iter()
                        .copied()
                        .filter(|b| b.ph.kind == PhKind::Body)
                        .collect();
                    if text_bodies.len() >= 2 && def.kind == Layout::Quote {
                        let p = format!("{path}/quote");
                        let quote_block = [Block::Par(crate::model::Par {
                            text: q.text.clone(),
                            ..crate::model::Par::default()
                        })];
                        let refs: Vec<(&Block, usize)> = quote_block.iter().zip(0..).collect();
                        let mut text = self.ph_text(&refs, text_bodies[0], &style, &p);
                        self.fit_text(
                            &mut text,
                            text_bodies[0].frame.w,
                            text_bodies[0].frame.h,
                            &p,
                        );
                        // The speaker stands right below the words, however
                        // many there are.
                        let said = measure(&text, text_bodies[0].frame.w, &self.fonts).height;
                        let end = text_bodies[0].frame.y + said + 24.0 * s;
                        let mut shape =
                            self.text_shape(&text_bodies[0].name, text_bodies[0].frame, text, &p);
                        if let ShapeKind::Text(t) = &mut shape.kind {
                            t.ph = Some(text_bodies[0].ph);
                            t.inherit_frame = true;
                        }
                        shapes.push(shape);
                        if !q.by.is_empty() || !q.role.is_empty() {
                            let by = text_bodies[1];
                            let level = by.level(0).clone();
                            let mut strong = level.clone();
                            strong.chars.bold = true;
                            strong.chars.color = ink;
                            let mut paras = Vec::new();
                            if !q.by.is_empty() {
                                let mut para = self.para(&q.by, &strong, &style, &p);
                                para.base = level.clone();
                                para.base.chars.lang.clone_from(&self.lang);
                                paras.push(para);
                            }
                            if !q.role.is_empty() {
                                paras.push(self.para(&q.role, &level, &style, &p));
                            }
                            let text = Text {
                                paras,
                                insets: by.insets,
                                base_insets: Some(by.insets),
                                anchor: by.anchor,
                                base_anchor: Some(by.anchor),
                                fit: self.fit,
                                columns: 1,
                                wrap: true,
                            };
                            let own = def.part.is_none();
                            let mut frame = by.frame;
                            if own {
                                frame.y = end.min(by.frame.y);
                            }
                            let mut shape = self.text_shape(&by.name, frame, text, &p);
                            if let ShapeKind::Text(t) = &mut shape.kind {
                                t.ph = Some(by.ph);
                                t.inherit_frame = !own;
                            }
                            shapes.push(shape);
                        }
                    } else {
                        let block = Block::Quote(Box::new(q.clone()));
                        self.element(
                            &block,
                            region,
                            ink,
                            &format!("{path}/quote"),
                            None,
                            &mut shapes,
                        );
                    }
                } else {
                    self.warn(&path, "the quote layout has no \"quote\"", None);
                }
            }
            Layout::Blank | Layout::TitleOnly => {
                let content = Content(body.iter().chain(&main).cloned().collect());
                let frame = if kind == Layout::Blank {
                    let m = design.tokens.margin;
                    Rect::new(
                        m,
                        m * 0.75,
                        design.size.width - 2.0 * m,
                        design.size.height - 1.5 * m,
                    )
                } else {
                    region
                };
                self.flow(
                    &content,
                    frame,
                    None,
                    ink,
                    &style,
                    &format!("{path}/content"),
                    &mut shapes,
                );
            }
            Layout::Auto
            | Layout::Text
            | Layout::Chart
            | Layout::Table
            | Layout::Numbers
            | Layout::Timeline
            | Layout::Team => {
                let host = bodies.first().copied();
                let has_text = body.iter().any(Block::is_text);
                let wide = main.len() == 1
                    && matches!(
                        main[0],
                        Block::Chart(_) | Block::Diagram(_) | Block::Code(_) | Block::Equation(_)
                    )
                    && has_text
                    && body.iter().all(Block::is_text);
                if wide {
                    // Text beside a chart: a third for the words, the rest for the chart.
                    let cols = region.split_columns(&[1.0, 2.0], design.tokens.gap);
                    let text = Content(body.clone());
                    self.flow(
                        &text,
                        cols[0],
                        None,
                        ink,
                        &style,
                        &format!("{path}/content"),
                        &mut shapes,
                    );
                    let at = format!("{path}/{}", field_of(&main[0]));
                    if main[0].place().is_some_and(Place::is_explicit) {
                        self.place_explicit(&main[0], ink, &at, &mut shapes);
                    } else {
                        self.element(&main[0], cols[1], ink, &at, None, &mut shapes);
                    }
                } else {
                    if main.is_empty() {
                        let content = Content(body.clone());
                        self.flow(
                            &content,
                            region,
                            host,
                            ink,
                            &style,
                            &format!("{path}/content"),
                            &mut shapes,
                        );
                    } else if body.is_empty()
                        && matches!(&main[..], [Block::Equation(e)] if !e.0.place.is_explicit())
                    {
                        // A formula by itself stands in the middle.
                        self.element(
                            &main[0],
                            region,
                            ink,
                            &format!("{path}/equation"),
                            None,
                            &mut shapes,
                        );
                    } else if body.is_empty() && main.len() == 1 {
                        let content = Content(main.clone());
                        self.flow(
                            &content,
                            region,
                            host,
                            ink,
                            &style,
                            &format!("{path}/{}", field_of(&main[0])),
                            &mut shapes,
                        );
                    } else {
                        let content = Content(body.iter().chain(&main).cloned().collect());
                        self.flow(
                            &content,
                            region,
                            None,
                            ink,
                            &style,
                            &format!("{path}/content"),
                            &mut shapes,
                        );
                    }
                }
            }
        }

        shapes.append(&mut takeaway);
        shapes.extend(origin);

        // Elements placed freely lie on top.
        for (i, block) in slide.elements.0.iter().enumerate() {
            let p = format!("{path}/elements/{i}");
            if block.place().is_some_and(Place::is_explicit)
                || block.places_itself()
                || block.is_text()
            {
                self.place_explicit(block, ink, &p, &mut shapes);
            } else {
                self.warn(
                    &p,
                    "the element has no position and was placed in the middle of the slide",
                    Some("give it \"x\", \"y\", \"width\" and \"height\", or an \"area\""),
                );
                self.place_explicit(block, ink, &p, &mut shapes);
            }
        }

        // Footer, date and slide number.
        // On a picture that fills the slide, small print is in the way.
        if def.footer && slide.footer.unwrap_or(!photo) {
            // A template's layouts bring their own footer placeholders.
            let own: Vec<&PhDef> = def
                .placeholders
                .iter()
                .filter(|p| {
                    matches!(
                        p.ph.kind,
                        PhKind::Date | PhKind::Footer | PhKind::SlideNumber
                    )
                })
                .collect();
            let footers: Vec<&PhDef> = if own.is_empty() {
                design.footers.iter().collect()
            } else {
                own
            };
            for f in footers {
                let text = match f.ph.kind {
                    PhKind::Footer => footer.text.clone().map(|t| Inline::plain(&t)),
                    PhKind::Date => footer.date.clone().map(|t| Inline::plain(&t)),
                    PhKind::SlideNumber => footer
                        .number
                        .unwrap_or(true)
                        .then(|| Inline(vec![Span::SlideNumber])),
                    _ => None,
                };
                let Some(text) = text.filter(|t| !t.is_empty()) else {
                    continue;
                };
                let text = match (f.ph.kind, text.0.as_slice()) {
                    (PhKind::Footer, [Span::Text(t)]) if self.taken.text => numbered(t),
                    _ => text,
                };
                let before = self.warnings.len();
                let mut para = self.para(&text, f.level(0), &style, "/footer");
                if f.ph.kind == PhKind::Footer && self.taken.text {
                    // The author did not write it.
                    self.warnings.truncate(before);
                }
                if f.ph.kind == PhKind::Date
                    && let (Some(kind), [run]) = (self.taken.date_field, para.runs.as_mut_slice())
                {
                    run.kind = RunKind::Date(kind);
                }
                let text = Text {
                    paras: vec![para],
                    insets: f.insets,
                    base_insets: Some(f.insets),
                    anchor: f.anchor,
                    base_anchor: Some(f.anchor),
                    fit: Fit::Report,
                    columns: 1,
                    wrap: true,
                };
                let mut shape = self.text_shape(&f.name, f.frame, text, "/footer");
                if let ShapeKind::Text(t) = &mut shape.kind {
                    t.ph = Some(f.ph);
                    t.inherit_frame = true;
                }
                shape.decorative = true;
                shapes.push(shape);
            }
        }

        self.place_icons(&mut shapes, 0);
        self.icons_in_text = false;

        // Speaker notes.
        let notes = self.notes_text(&slide.notes, &format!("{path}/notes"));
        let comments = self.comments_of(&slide.comments, 0, &format!("{path}/comments"));

        let background =
            background.or_else(|| turned.then(|| Fill::Solid(design.background(layout))));
        let mut background_bitmap = None;
        let background_picture = slide.background_picture.as_ref().and_then(|b| {
            let mut at = format!("{path}/background_picture");
            if !b.1 {
                at.push_str("/src");
            }
            let media = self.load(&b.0.src, &at)?;
            background_bitmap = self.load_fallback(media, None, &at);
            Some(media)
        });
        if photo {
            if !(0.0..=1.0).contains(&shade) {
                self.error(
                    &format!("{path}/background_picture/shade"),
                    "the shade is a number from 0 to 1",
                    None,
                );
            } else if shade > 0.0 {
                // The quotation mark is no logo: it stands on the veil.
                if hides && def.part.is_none() && kind == Layout::Quote {
                    let mut decor = def.decor.clone();
                    for shape in &mut decor {
                        if let ShapeKind::Text(t) = &mut shape.kind {
                            recolor(&mut t.text, self.accent_on(ink));
                        }
                    }
                    shapes.splice(0..0, decor);
                }
                let veil = veil(&shapes, (cover, shade), design);
                shapes.insert(0, veil);
            }
        }
        if let Some(name) = &slide.section
            && (name.trim().is_empty() || name.len() > 255)
        {
            self.error(
                &format!("{path}/section"),
                "the name of a section is 1 to 255 characters long",
                None,
            );
        }

        // Counted before the lines look for their elements, so that the
        // search stays small.
        let mut all = Vec::new();
        crate::scene::flat(&shapes, &mut all);
        let count = all.len();
        let composed = std::mem::take(&mut self.composed);
        if count > self.limits.max_shapes_per_slide {
            self.pending.clear();
            self.error(
                &path,
                format!(
                    "the slide has {} shapes; {} is the most",
                    count, self.limits.max_shapes_per_slide
                ),
                Some("spread the content over several slides"),
            );
            shapes.truncate(self.limits.max_shapes_per_slide);
        }
        // Lines that name elements find them now.
        self.attach(&mut shapes, &composed);
        self.find_triggers(&mut shapes, &composed);

        // Shortcuts of the slide are laid out as if they stood in "content".
        // Problems and shapes are told by the name the author used.
        let mut renames: Vec<(String, String)> = Vec::new();
        // A shortcut that is a text alone has no fields to point to.
        let alone = [
            (
                slide.diagram.as_ref().is_some_and(|d| d.1),
                "diagram",
                "source",
            ),
            (slide.code.as_ref().is_some_and(|c| c.1), "code", "text"),
            (
                slide.equation.as_ref().is_some_and(|e| e.1),
                "equation",
                "tex",
            ),
        ];
        if !slide.bullets.is_empty() {
            renames.push((
                format!("{path}/content/{}", slide.content.0.len()),
                format!("{path}/bullets"),
            ));
        }
        for (k, block) in main.iter().enumerate() {
            let name = field_of(block);
            renames.push((
                format!("{path}/content/{}", body.len() + k),
                format!("{path}/{name}"),
            ));
            renames.push((format!("{path}/{name}/0"), format!("{path}/{name}")));
        }
        let rename = |p: &mut String| {
            for (from, to) in &renames {
                if let Some(rest) = p.strip_prefix(from.as_str())
                    && (rest.is_empty() || rest.starts_with('/'))
                {
                    *p = format!("{to}{rest}");
                    break;
                }
            }
            for (_, name, field) in alone.iter().filter(|a| a.0) {
                if *p == format!("{path}/{name}/{field}") {
                    *p = format!("{path}/{name}");
                }
            }
        };
        fn each(shapes: &mut [Shape], f: &dyn Fn(&mut String)) {
            for shape in shapes {
                f(&mut shape.path);
                if let ShapeKind::Group(inner) = &mut shape.kind {
                    each(inner, f);
                }
            }
        }
        each(&mut shapes, &rename);
        for list in [
            self.errors.get_mut(first_error..),
            self.warnings.get_mut(first_warning..),
        ] {
            list.into_iter().flatten().for_each(|p| rename(&mut p.path));
        }

        if let Some(spec) = &slide.build {
            self.build_up(spec, &mut shapes, &format!("{path}/build"));
        }
        self.settle_effects(&mut shapes, &path);
        let transition = match &slide.transition {
            Some(t) => self.transition(t, &format!("{path}/transition")),
            None => self.transition.clone(),
        };

        SceneSlide {
            master,
            layout,
            shapes,
            notes,
            comments,
            background,
            background_picture,
            background_bitmap,
            turned,
            bare: hides,
            hidden: slide.hidden,
            transition,
            section: slide.section.clone().filter(|n| !n.trim().is_empty()),
            title: slide.title.to_plain(),
            path,
        }
    }
}
