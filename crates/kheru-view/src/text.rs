//! Text in a frame: breaks it into lines, places them and draws them.
//!
//! Text is set in the font it names, where a program has handed that over.
//! Otherwise it is drawn with Liberation Sans, which is as wide as Arial,
//! stretched or condensed to about the width the font has, so that lines end
//! where they would.

use std::rc::Rc;
use std::sync::Arc;

use iteru::font::{ASCENT, DESCENT, Fonts, PathSink, SLANT, turns};
use unicode_bidi::{Level, ParagraphBidiInfo};

use zeno::{Cap, Join};

use crate::canvas::{Canvas, Matrix, Outline, Paint, Pen, Rgba, Step};
use crate::fonts::{self, Family};
use crate::math::Formula;
use crate::pixels::Pixels;
use crate::style::{Effects, Fill, Line};

/// Stands in the text where a formula is.
pub const OBJECT: &str = "\u{FFFC}";

/// The most characters of one frame that are drawn.
const MAX_CHARS: usize = 100_000;
/// The most characters that are drawn in one go.
const MAX_RUN: usize = 2000;

/// A stretch of text that looks the same.
#[derive(Debug, Clone)]
pub struct Span {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Rgba,
    pub highlight: Option<Rgba>,
    /// How far it is raised, as a share of the size.
    pub raise: f64,
    pub tracking: f64,
    pub face: Face,
    /// A line around the letters: its width and colour.
    pub edge: Option<(f64, Rgba)>,
    /// What one colour cannot show: such letters are kept, and drawn by
    /// whoever asked for them.
    pub fancy: Option<Rc<Fancy>>,
    /// Which characters stand upright in a line that runs downwards.
    pub upright: Upright,
    /// A formula instead of the text, which is [`OBJECT`] then.
    pub formula: Option<Rc<Formula>>,
    /// A picture instead of the text, as high as the letters are large: the
    /// mark of a list.
    pub picture: Option<Rc<Pixels>>,
    /// The number of a piece whose place is asked for.
    pub gap: Option<u32>,
}

/// The middles of marked pieces of text on their baselines, in pixels.
pub type Gaps = std::cell::RefCell<std::collections::BTreeMap<u32, (f64, f64)>>;

/// Fills other than a colour, lines of their own, and effects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fancy {
    pub fill: Option<Fill>,
    pub edge: Option<Line>,
    pub effects: Effects,
}

/// Which characters stand upright in a line that runs downwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Upright {
    #[default]
    None,
    /// Those of East Asian scripts.
    Wide,
    /// All, each in a square of its own.
    All,
}

/// What is known of a typeface.
#[derive(Clone)]
pub struct Face {
    /// The font itself, if there is one.
    own: Option<Rc<Family>>,
    /// How wide it is, compared with Arial.
    pub wide: f64,
    /// All characters as wide as this, in em.
    pub mono: Option<f64>,
    /// The height of a line, in em.
    pub line: f64,
    /// How far the baseline is below the top, in em.
    pub ascent: f64,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Face({}, {})", self.wide, self.own.is_some())
    }
}

impl Face {
    pub const ARIAL: Self = Self::new(1.0, None, 1.2, 0.95);

    const fn new(wide: f64, mono: Option<f64>, line: f64, ascent: f64) -> Self {
        Self {
            own: None,
            wide,
            mono,
            line,
            ascent,
        }
    }

    /// The typeface of a name, with the font itself if there is one.
    pub fn of(name: &str) -> Self {
        let known = Self::known(name);
        let Some(own) = fonts::family(name) else {
            return known.unwrap_or(Self::ARIAL);
        };
        let (line, ascent) = known.map_or((own.line, own.ascent), |k| (k.line, k.ascent));
        Self {
            own: Some(own),
            ..Self::new(1.0, None, line, ascent)
        }
    }

    /// The fonts to set text with and whether the letters are to be slanted.
    fn set(&self, italic: bool) -> (Arc<Fonts>, bool) {
        self.own
            .as_ref()
            .and_then(|f| f.set(italic))
            .map_or_else(|| (fonts::plain(), italic), |(f, s)| (Arc::clone(f), s))
    }

    /// What is known of a typeface by its name.
    fn known(name: &str) -> Option<Self> {
        let mono = |line, ascent| Self::new(1.0, Some(0.6), line, ascent);
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "arial" | "helvetica" | "liberation sans" | "arimo" => Self::ARIAL,
            "calibri" | "carlito" | "calibri light" => Self::new(0.90, None, 1.22, 0.952),
            "aptos" | "aptos display" => Self::new(0.98, None, 1.28, 0.97),
            "segoe ui" | "segoe ui light" | "segoe ui semibold" => {
                Self::new(0.98, None, 1.33, 1.079)
            }
            "inter" | "roboto" | "open sans" | "source sans pro" => {
                Self::new(0.98, None, 1.21, 0.95)
            }
            "georgia" | "gelasio" => Self::new(1.04, None, 1.2, 0.96),
            "times new roman" | "times" | "liberation serif" | "tinos" => {
                Self::new(0.90, None, 1.2, 0.94)
            }
            "cambria" | "cambria math" | "caladea" | "garamond" | "palatino" => {
                Self::new(0.95, None, 1.2, 0.96)
            }
            "verdana" => Self::new(1.16, None, 1.215, 1.005),
            "arial narrow" => Self::new(0.82, None, 1.2, 0.95),
            "century gothic" => Self::new(1.06, None, 1.2, 1.0),
            "consolas" => Self::new(1.0, Some(0.55), 1.2, 0.94),
            "courier new" | "courier" | "cousine" | "liberation mono" => mono(1.2, 0.9),
            "menlo" | "monaco" => mono(1.2, 0.95),
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// Space between lines or paragraphs: a share of the line or points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Space {
    Share(f64),
    Points(f64),
}

/// A paragraph with everything worked out.
#[derive(Debug, Clone)]
pub struct Para {
    pub spans: Vec<Span>,
    pub bullet: Option<Span>,
    pub align: Align,
    /// Whether it is read from right to left.
    pub rtl: bool,
    pub margin: f64,
    pub right: f64,
    pub indent: f64,
    pub leading: Space,
    pub before: Space,
    pub after: Space,
    pub tabs: Vec<f64>,
    /// The size of an empty line.
    pub size: f64,
    pub face: Face,
    pub upright: Upright,
}

/// Where in its frame the text stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Some characters of a span on a line.
struct Piece {
    span: usize,
    text: String,
    x: f64,
    width: f64,
}

struct Row {
    para: usize,
    pieces: Vec<Piece>,
    bullet: Option<f64>,
    height: f64,
    /// From the top of the line to its baseline.
    base: f64,
    /// How high the letters of the line are with their room, and how much
    /// of that is above the baseline.
    tall: f64,
    up: f64,
    before: f64,
    wide: f64,
    last: bool,
}

/// Lines ready to be drawn.
pub struct Laid {
    rows: Vec<Row>,
    pub height: f64,
    /// The widest line with its margins.
    pub width: f64,
    /// Whether there was too much text, and the rest of it is missing.
    pub cut: bool,
    /// Whether the lines follow each other the other way round, as those
    /// that run downwards from left to right do.
    pub back: bool,
}

/// What is drawn on: the picture, or a list of what is to be drawn.
pub struct Board<'a> {
    pub canvas: &'a mut Canvas,
    pub kept: Option<Kept>,
    pub gaps: Option<&'a Gaps>,
}

/// Letters that are to be drawn, or bent first.
#[derive(Default)]
pub struct Kept {
    pub marks: Vec<Mark>,
    pub rows: Vec<RowAt>,
    steps: usize,
    run: usize,
    /// Whether there was too much to keep.
    pub cut: bool,
}

/// Where a line of text lies.
#[derive(Debug, Clone, Copy)]
pub struct RowAt {
    /// The room of its letters: x, y, width and height.
    pub frame: [f64; 4],
    pub base: f64,
    pub align: Align,
    /// How far letters reach below the line they stand on.
    pub drop: f64,
}

/// One thing that is drawn.
pub struct Mark {
    pub outline: Outline,
    pub pen: Option<Pen>,
    pub ink: Ink,
    pub row: usize,
    /// Marks of one stretch of text have the same number.
    pub run: usize,
    pub fancy: Option<Rc<Fancy>>,
    /// Where in the outline each glyph begins, and the middle of its room.
    pub glyphs: Vec<(usize, f64)>,
    pub letters: bool,
}

pub enum Ink {
    Color(Rgba),
    /// The fill of the fancy one, or its line.
    Fill,
    Edge,
    Picture(Rc<Pixels>, (f64, f64, f64, f64)),
}

/// The most steps of outlines that are kept.
const MAX_KEPT: usize = 2_000_000;

impl Board<'_> {
    fn put(&mut self, m: &Matrix, mark: Mark) {
        if let Some(kept) = &mut self.kept {
            kept.steps += mark.outline.0.len() + 16;
            if kept.steps > MAX_KEPT {
                kept.cut = true;
                return;
            }
            let (row, run) = (kept.rows.len().saturating_sub(1), kept.run);
            kept.marks.push(Mark { row, run, ..mark });
            return;
        }
        match &mark.ink {
            Ink::Color(c) => {
                let paint = Paint::Solid(*c);
                match &mark.pen {
                    Some(pen) => {
                        if let Some(c) = self.canvas.cover(&mark.outline, m, Some(pen)) {
                            self.canvas.paint(&c, &paint, m);
                        }
                    }
                    None if mark.letters => self.canvas.fill_text(&mark.outline, m, &paint),
                    None => self.canvas.fill(&mark.outline, m, &paint),
                }
            }
            Ink::Picture(pixels, frame) => {
                let paint = Paint::Picture {
                    pixels,
                    frame: *frame,
                    opacity: 1.0,
                    tiles: None,
                };
                self.canvas.fill(&mark.outline, m, &paint);
            }
            // These are kept always.
            Ink::Fill | Ink::Edge => {}
        }
    }
}

impl Mark {
    fn new(outline: Outline, ink: Ink, span: &Span) -> Self {
        Self {
            outline,
            pen: None,
            ink,
            row: 0,
            run: 0,
            fancy: span.fancy.clone(),
            glyphs: Vec::new(),
            letters: false,
        }
    }
}

/// Says that what follows is read from right to left.
const RIGHT_TO_LEFT: char = '\u{200F}';

fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD)
}

/// Signs that take no room and are not drawn.
fn is_silent(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0x202A..=0x202E | 0x2060..=0x2064 | 0xFEFF)
}

/// How wide text in a typeface is.
pub fn width_in(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
    let span = Span {
        text: String::new(),
        size,
        bold,
        italic,
        underline: false,
        strike: false,
        color: [0, 0, 0, 255],
        highlight: None,
        raise: 0.0,
        tracking: 0.0,
        face: Face::of(family),
        edge: None,
        fancy: None,
        upright: Upright::None,
        formula: None,
        picture: None,
        gap: None,
    };
    width_of(&span, text)
}

/// The side of the square a character stands in that is stacked, in em, and
/// how far below its upper side the letters stand. Measured in PowerPoint.
fn cell_of(c: char) -> f64 {
    if is_wide(c) { 1.19 } else { 1.308 }
}
const CELL_FOOT: f64 = 1.05;

fn width_of(span: &Span, text: &str) -> f64 {
    if let Some(f) = &span.formula {
        return if text.is_empty() { 0.0 } else { f.width };
    }
    if let Some(p) = &span.picture {
        return PICTURE * span.size * p.width as f64 / p.height.max(1) as f64;
    }
    let count = text.chars().filter(|c| !is_silent(*c)).count() as f64;
    if span.upright == Upright::All {
        let cells = text.chars().filter(|c| !is_silent(*c)).map(cell_of);
        return cells.sum::<f64>() * span.size + count * span.tracking;
    }
    let (fonts, _) = span.face.set(span.italic);
    let natural = if let Some(w) = span.face.mono {
        count * w * span.size
    } else if text.chars().any(|c| !fonts.has(c) && !is_silent(c)) {
        // Characters the font lacks take the room of a box.
        let mut w = 0.0;
        let mut known = String::new();
        for c in text.chars() {
            if fonts.has(c) {
                known.push(c);
            } else if is_wide(c) {
                w += span.size;
            } else if !is_silent(c) {
                w += span.size * 0.6;
            }
        }
        w + fonts.width(&known, span.size, span.bold) * span.face.wide
    } else {
        let clean: String = text.chars().filter(|c| !is_silent(*c)).collect();
        fonts.width(&clean, span.size, span.bold) * span.face.wide
    };
    natural + count * span.tracking
}

/// Splits text where a line may end: after spaces and hyphens, and around
/// East Asian characters.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut last: Option<char> = None;
    for (i, c) in text.char_indices() {
        let cut = match last {
            Some('\t') => true,
            Some(_) if c == '\t' => true,
            Some(' ') => c != ' ',
            Some('-' | '\u{2010}' | '\u{2013}' | '\u{2014}' | '/') => c.is_alphabetic(),
            Some(l) => {
                (is_wide(l) || is_wide(c)) && c != ' ' && !"、。，．）」』！？：；".contains(c)
            }
            None => false,
        };
        if cut && i > start {
            out.push(&text[start..i]);
            start = i;
        }
        last = Some(c);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// Breaks paragraphs into lines for a width. `None` lets them run on.
pub fn lay(paras: &[Para], width: Option<f64>, scale: f64, less: f64) -> Laid {
    let mut rows: Vec<Row> = Vec::new();
    let mut left = MAX_CHARS;
    let mut too_long = false;
    for (p, para) in paras.iter().enumerate() {
        let avail = width.map(|w| (w - para.margin - para.right).max(1.0));
        let first = para.indent;
        // A bullet pushes the text to the margin, or behind itself.
        let bullet = para.bullet.as_ref().map(|b| width_of(b, &b.text));
        let start = match bullet {
            Some(w) if first < 0.0 && first + w <= 0.0 => 0.0,
            Some(w) => first + w,
            None => first,
        };
        let begin = rows.len();
        let mut pieces: Vec<Piece> = Vec::new();
        let mut x = start;
        // Spaces at the end of a line do not count for its width.
        let mut open = 0.0;
        // The start of the word being read, which may go on over spans.
        let mut word_at = 0usize;
        let mut close = |pieces: &mut Vec<Piece>, wide: f64, last: bool| {
            rows.push(Row {
                para: p,
                pieces: std::mem::take(pieces),
                bullet: None,
                height: 0.0,
                base: 0.0,
                tall: 0.0,
                up: 0.0,
                before: 0.0,
                wide,
                last,
            });
        };
        'spans: for (s, span) in para.spans.iter().enumerate() {
            for (n, line) in span.text.split('\n').enumerate() {
                if n > 0 {
                    close(&mut pieces, x - open, true);
                    (x, open, word_at) = (0.0, 0.0, 0);
                }
                for (w, word) in words(line).into_iter().enumerate() {
                    let count = word.chars().count();
                    if left < count {
                        too_long = true;
                        break 'spans;
                    }
                    left -= count;
                    if word == "\t" {
                        let at = x + para.margin;
                        let stop = para
                            .tabs
                            .iter()
                            .copied()
                            .find(|t| *t > at + 0.1)
                            .unwrap_or_else(|| ((at + 0.1) / 72.0).floor() * 72.0 + 72.0);
                        x = stop - para.margin;
                        open = 0.0;
                        word_at = pieces.len();
                        continue;
                    }
                    let bare = word.trim_end_matches(' ');
                    let wide = width_of(span, word);
                    let solid = if bare.len() == word.len() {
                        wide
                    } else {
                        width_of(span, bare)
                    };
                    // A word that goes on from the span before stays with it.
                    let starts = w > 0
                        || pieces
                            .last()
                            .is_none_or(|l| l.text.ends_with([' ', '-']) || word.starts_with(' '));
                    if starts {
                        word_at = pieces.len();
                    }
                    if let Some(avail) = avail
                        && x + solid > avail + 0.05
                        && !bare.is_empty()
                        && !pieces.is_empty()
                    {
                        let moved = if word_at > 0 {
                            pieces.split_off(word_at.min(pieces.len()))
                        } else if starts {
                            Vec::new()
                        } else {
                            // The word fills the line by itself.
                            Vec::new()
                        };
                        let trail = pieces.last().map_or(0.0, |l: &Piece| {
                            let s = &para.spans[l.span];
                            l.width - width_of(s, l.text.trim_end_matches(' '))
                        });
                        let end = pieces.last().map_or(0.0, |l| l.x + l.width) - trail;
                        close(&mut pieces, end, false);
                        let shift = moved.first().map_or(0.0, |m| m.x);
                        x = 0.0;
                        for mut m in moved {
                            m.x -= shift;
                            x = m.x + m.width;
                            pieces.push(m);
                        }
                        word_at = 0;
                    }
                    // A word longer than a line is cut where the line ends.
                    let mut rest = word;
                    if let Some(avail) = avail
                        && x + solid > avail + 0.05
                        && pieces.is_empty()
                    {
                        loop {
                            // Only what fits is measured, not all that is
                            // left each time.
                            let bare = rest.trim_end_matches(' ').len();
                            let mut used = 0.0;
                            let mut cut = 0;
                            for (i, c) in rest[..bare].char_indices() {
                                used += width_of(span, c.encode_utf8(&mut [0; 4]));
                                if used > avail - x + 0.05 && cut > 0 {
                                    break;
                                }
                                cut = i + c.len_utf8();
                            }
                            if cut >= bare {
                                break;
                            }
                            let (head, tail) = rest.split_at(cut);
                            let w = width_of(span, head);
                            pieces.push(Piece {
                                span: s,
                                text: head.to_owned(),
                                x,
                                width: w,
                            });
                            close(&mut pieces, x + w, false);
                            (x, word_at) = (0.0, 0);
                            rest = tail;
                        }
                    }
                    let wide = if rest.len() == word.len() {
                        wide
                    } else {
                        width_of(span, rest)
                    };
                    let trail = wide - width_of(span, rest.trim_end_matches(' '));
                    // Neighbours of one span are set together, with their
                    // kerning, as long as they stay on the line.
                    pieces.push(Piece {
                        span: s,
                        text: rest.to_owned(),
                        x,
                        width: wide,
                    });
                    open = if rest.trim().is_empty() {
                        open + wide
                    } else {
                        trail
                    };
                    x += wide;
                }
            }
        }
        close(&mut pieces, x - open, true);
        // Heights, now that the lines are known.
        let many = rows.len();
        for (i, row) in rows[begin..].iter_mut().enumerate() {
            let mut tall = 0.0_f64;
            let mut up = 0.0_f64;
            let mut down = 0.0_f64;
            let mut look = |size: f64, face: &Face, upright: Upright| {
                if upright == Upright::All {
                    // Squares of all sizes have one line through their
                    // middles.
                    tall = tall.max(size * 1.308);
                    up = tall / 2.0;
                    return;
                }
                tall = tall.max(size * face.line);
                up = up.max(size * face.ascent);
            };
            for piece in &row.pieces {
                let s = &para.spans[piece.span];
                let size = if s.raise == 0.0 {
                    s.size
                } else {
                    s.size / 0.66
                };
                look(size, &s.face, s.upright);
            }
            if row.pieces.is_empty() {
                look(para.size, &para.face, para.upright);
            }
            // A formula may reach further up and down than letters.
            for piece in &row.pieces {
                if let Some(f) = &para.spans[piece.span].formula {
                    down = down.max(tall - up).max(f.descent);
                    up = up.max(f.ascent);
                    tall = tall.max(up + down);
                }
            }
            let (height, base) = match para.leading {
                Space::Share(f) => {
                    let f = (f - less).clamp(0.1, 20.0);
                    // What is more than one line goes above the text, and
                    // what is less is taken there.
                    (tall * f, up + tall * (f - 1.0))
                }
                Space::Points(h) => (h, up + (h - tall) * 0.8),
            };
            let side = |space: Space| match space {
                Space::Share(f) => tall * f * scale,
                Space::Points(v) => v * scale,
            };
            (row.tall, row.up) = (tall, up);
            row.height = height;
            row.base = base;
            if i == 0 {
                row.before = if begin == 0 { 0.0 } else { side(para.before) };
                row.bullet = bullet.map(|_| first);
            }
            if begin + i + 1 == many && p + 1 < paras.len() {
                row.height += side(para.after);
            }
        }
        if too_long {
            break;
        }
    }
    let height = rows.iter().map(|r| r.before + r.height).sum();
    let width = rows
        .iter()
        .map(|r| {
            let p = &paras[r.para];
            r.wide + p.margin + p.right
        })
        .fold(0.0, f64::max);
    Laid {
        rows,
        height,
        width,
        cut: too_long,
        back: false,
    }
}

/// Collects the outline of a glyph, upside up.
struct Glyph<'a> {
    out: &'a mut Outline,
    x: f64,
    y: f64,
    across: f64,
    up: f64,
    slant: f64,
}

impl Glyph<'_> {
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        let (x, y) = (f64::from(x), f64::from(y));
        (
            self.x + x * self.across + y * self.up * self.slant,
            self.y - y * self.up,
        )
    }
}

impl PathSink for Glyph<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.out.0.push(Step::Move(p.0, p.1));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.out.0.push(Step::Line(p.0, p.1));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let (c, p) = (self.at(a, b), self.at(x, y));
        self.out.0.push(Step::Quad(c.0, c.1, p.0, p.1));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (q, r, p) = (self.at(a, b), self.at(c, d), self.at(x, y));
        self.out.0.push(Step::Cubic(q.0, q.1, r.0, r.1, p.0, p.1));
    }
    fn close(&mut self) {
        self.out.0.push(Step::Close);
    }
}

/// The outline of text set in one line from a point on its baseline.
/// Returns whether every character was there.
pub fn outline(span: &Span, text: &str, x: f64, y: f64, extra: f64) -> (Outline, bool) {
    outline_of(span, text, (x, y), extra, &mut Vec::new())
}

/// The same, which also says where each glyph begins and the middle of its
/// room.
fn outline_of(
    span: &Span,
    text: &str,
    (x, y): (f64, f64),
    extra: f64,
    glyphs: &mut Vec<(usize, f64)>,
) -> (Outline, bool) {
    let (fonts, slanted) = span.face.set(span.italic);
    let mut out = Outline::default();
    let mut whole = true;
    let slant = if slanted { SLANT } else { 0.0 };
    let begins = std::cell::Cell::new(0);
    let mut draw = |font: usize, glyph: u32, x: f64, y: f64, wide: f64| {
        let per = span.size / fonts.units_of(font);
        let mut sink = Glyph {
            out: &mut out,
            x,
            y,
            across: per * wide,
            up: per,
            slant,
        };
        fonts.outline_of(font, glyph, &mut sink);
        begins.set(sink.out.0.len());
    };
    let stands = |c: char| match span.upright {
        Upright::None => false,
        Upright::Wide => is_wide(c),
        Upright::All => true,
    };
    let plain = !text.chars().any(stands)
        && span.face.mono.is_none()
        && span.tracking == 0.0
        && (extra == 0.0 || !text.contains(' '))
        && text.chars().all(|c| fonts.has(c) || is_silent(c));
    if plain {
        // The sign for text from right to left says which way brackets
        // turn that stand by themselves.
        let back = text.starts_with(RIGHT_TO_LEFT).then_some(RIGHT_TO_LEFT);
        let clean: String = back
            .into_iter()
            .chain(text.chars().filter(|c| !is_silent(*c)))
            .collect();
        let (placed, all) = fonts.place(&clean, span.size, span.bold);
        for (i, g) in placed.iter().enumerate() {
            let end = placed.get(i + 1).map_or(all, |n| n.x).max(g.x);
            glyphs.push((begins.get(), x + f64::midpoint(g.x, end) * span.face.wide));
            if let Some(glyph) = g.glyph {
                draw(
                    g.font,
                    glyph,
                    x + g.x * span.face.wide,
                    y - g.y,
                    span.face.wide,
                );
            }
        }
        return (out, true);
    }
    // One character after the other.
    let mut pen = x;
    let mut boxes = Vec::new();
    let mut turned = Vec::new();
    for c in text.chars().filter(|c| !is_silent(*c)) {
        let s = c.encode_utf8(&mut [0; 4]).to_owned();
        let wide = width_of(span, &s);
        glyphs.push((begins.get(), pen + wide / 2.0));
        if stands(c) && fonts.has(c) {
            // Drawn level around its middle, and turned back.
            let (placed, natural) = fonts.place(&s, span.size, span.bold);
            let foot = if span.upright == Upright::All {
                (CELL_FOOT - cell_of(c) / 2.0) * span.size
            } else {
                0.38 * span.size
            };
            let from = begins.get();
            for g in placed {
                if let Some(glyph) = g.glyph {
                    let left = (g.x - natural / 2.0) * span.face.wide;
                    draw(g.font, glyph, left, foot - g.y, span.face.wide);
                }
            }
            let middle = if span.upright == Upright::All {
                y
            } else {
                y - 0.38 * span.size
            };
            turned.push((
                from..begins.get(),
                pen + (wide - span.tracking) / 2.0,
                middle,
            ));
        } else if fonts.has(c) {
            let (placed, natural) = fonts.place(&s, span.size, span.bold);
            // In a font whose characters are equally wide, each stands in
            // the middle of its cell.
            let (shift, by) = match span.face.mono {
                Some(w) => {
                    let cell = w * span.size;
                    let by = (cell / natural.max(1.0e-9)).clamp(0.5, 1.0);
                    ((cell - natural * by) / 2.0, by)
                }
                None => (0.0, span.face.wide),
            };
            for g in placed {
                if let Some(glyph) = g.glyph {
                    draw(g.font, glyph, pen + shift + g.x * by, y - g.y, by);
                }
            }
        } else if !c.is_whitespace() {
            whole = false;
            boxes.push((pen, wide - span.tracking));
        }
        pen += wide + if c == ' ' { extra } else { 0.0 };
    }
    for (part, x, y) in turned {
        let back = Matrix([0.0, -1.0, 1.0, 0.0, x, y]);
        let steps = Outline(out.0[part.clone()].to_vec()).moved(&back);
        out.0[part].clone_from_slice(&steps.0);
    }
    for (x, wide) in boxes {
        let (a, t) = (span.size * 0.06, span.size * 0.06);
        let (w, h) = ((wide - 2.0 * a).max(0.1), span.size * 0.72);
        out.figure(&[
            (x + a, y - h),
            (x + a + w, y - h),
            (x + a + w, y),
            (x + a, y),
        ]);
        // The other way round, so that the middle stays open.
        out.figure(&[
            (x + a + t, y - h + t),
            (x + a + t, y - t),
            (x + a + w - t, y - t),
            (x + a + w - t, y - h + t),
        ]);
    }
    (out, whole)
}

/// How high a picture that marks a list is, in sizes of the mark. It stands
/// on the line the letters stand on. Measured in PowerPoint.
const PICTURE: f64 = 0.695;

/// Draws one stretch of text from a point on its baseline. Returns whether
/// every character was there.
#[cfg(test)]
pub fn draw_span(
    canvas: &mut Canvas,
    m: &Matrix,
    span: &Span,
    text: &str,
    at: (f64, f64),
    extra: f64,
) -> bool {
    let mut board = Board {
        canvas,
        kept: None,
        gaps: None,
    };
    board.span(m, span, text, at, extra)
}

impl Board<'_> {
    /// Draws or keeps one stretch of text from a point on its baseline.
    pub fn span(
        &mut self,
        m: &Matrix,
        span: &Span,
        text: &str,
        at: (f64, f64),
        extra: f64,
    ) -> bool {
        if let Some(kept) = &mut self.kept {
            kept.run += 1;
        }
        if let (Some(all), Some(number)) = (self.gaps, span.gap) {
            let middle = m.apply(at.0 + width_of(span, text) / 2.0, at.1);
            all.borrow_mut().entry(number).or_insert(middle);
        }
        self.stretch(m, span, text, at, extra)
    }

    fn stretch(&mut self, m: &Matrix, span: &Span, text: &str, at: (f64, f64), extra: f64) -> bool {
        let (x, y) = at;
        if let Some(f) = span.formula.as_ref().filter(|_| !text.is_empty()) {
            let to = Matrix::shift(x, y - span.raise * span.size);
            for (outline, color) in &f.marks {
                let mark = Mark {
                    glyphs: vec![(0, x + f.width / 2.0)],
                    letters: true,
                    ..Mark::new(outline.moved(&to), Ink::Color(*color), span)
                };
                self.put(m, mark);
            }
            return !f.missing;
        }
        if let Some(p) = &span.picture {
            let (w, h) = (width_of(span, text), PICTURE * span.size);
            let top = y - h;
            let mut pixels = Rc::clone(p);
            while pixels.height > 2 && pixels.height as f64 > 2.0 * h * m.size() {
                pixels = pixels.half();
            }
            let ink = Ink::Picture(pixels, (x, top, w, h));
            self.put(m, Mark::new(Outline::rect(x, top, w, h), ink, span));
            return true;
        }
        // A very long line is drawn piece by piece.
        if let Some((i, _)) = text.char_indices().nth(MAX_RUN) {
            let (mut x, mut whole, mut rest) = (x, true, text);
            let mut cut = Some(i);
            while !rest.is_empty() && !self.canvas.late() {
                let (head, tail) = rest.split_at(cut.unwrap_or(rest.len()));
                whole &= self.stretch(m, span, head, (x, y), extra);
                x += width_of(span, head) + extra * head.matches(' ').count() as f64;
                rest = tail;
                cut = rest.char_indices().nth(MAX_RUN).map(|(i, _)| i);
            }
            return whole;
        }
        let fancy = span.fancy.as_ref().filter(|_| self.kept.is_some());
        let (filled, lined) = (
            fancy.is_some_and(|f| f.fill.is_some()),
            fancy.is_some_and(|f| f.edge.is_some()),
        );
        let ink = || {
            if filled {
                Ink::Fill
            } else {
                Ink::Color(span.color)
            }
        };
        let spaces = text.chars().filter(|c| *c == ' ').count() as f64;
        let width = width_of(span, text) + extra * spaces;
        if let Some(c) = span.highlight {
            let r = Outline::rect(
                x,
                y - ASCENT * span.size,
                width,
                (ASCENT + DESCENT) * span.size,
            );
            let mark = Mark {
                fancy: None,
                ..Mark::new(r, Ink::Color(c), span)
            };
            self.put(m, mark);
        }
        let mut glyphs = Vec::new();
        let foot = y - span.raise * span.size;
        let (outline, whole) = outline_of(span, text, (x, foot), extra, &mut glyphs);
        let edge = if lined {
            let pen = span.fancy.as_ref().and_then(|f| f.edge.as_ref());
            pen.map(|l| (l.pen.clone(), Ink::Edge))
        } else {
            span.edge.map(|(width, color)| {
                let pen = Pen {
                    width,
                    dash: Vec::new(),
                    cap: Cap::Butt,
                    join: Join::Round,
                    ..Pen::default()
                };
                (pen, Ink::Color(color))
            })
        };
        let again = edge.map(|(pen, ink)| Mark {
            pen: Some(pen),
            glyphs: if self.kept.is_some() {
                glyphs.clone()
            } else {
                Vec::new()
            },
            ..Mark::new(outline.clone(), ink, span)
        });
        let mark = Mark {
            glyphs,
            letters: true,
            ..Mark::new(outline, ink(), span)
        };
        self.put(m, mark);
        if let Some(again) = again {
            self.put(m, again);
        }
        let bare = span.color[3] == 0 && !filled;
        let thick = (span.size * 0.06).max(0.4);
        let mut bar = |y: f64| {
            let ink = match span.edge {
                _ if bare && lined => Ink::Edge,
                Some((_, c)) if bare => Ink::Color(c),
                _ => ink(),
            };
            self.put(m, Mark::new(Outline::rect(x, y, width, thick), ink, span));
        };
        if span.underline {
            bar(y + span.size * 0.1);
        }
        if span.strike {
            bar(y - span.size * 0.3);
        }
        whole
    }
}

/// How wide a text is in a style.
pub fn width(span: &Span, text: &str) -> f64 {
    width_of(span, text)
}

/// A part of a line that is drawn in one go.
struct Stretch {
    span: usize,
    text: String,
}

impl Row {
    /// Draws a line some of which is read from right to left. `at` is where
    /// it begins: its left end, or its right end in a paragraph that is read
    /// from there.
    fn both_ways(
        &self,
        board: &mut Board,
        m: &Matrix,
        para: &Para,
        at: (f64, f64),
        extra: f64,
    ) -> bool {
        let (edge, base) = at;
        let mut whole = true;
        // How far from the beginning something stands that is so wide.
        let left_of = |from: f64, wide: f64| {
            if para.rtl {
                edge - from - wide
            } else {
                edge + from
            }
        };
        if let (Some(b), Some(from)) = (&para.bullet, self.bullet) {
            let x = left_of(from, width_of(b, &b.text));
            whole &= board.span(m, b, &b.text, (x, base), 0.0);
        }
        // Tabs part a line; every part turns by itself.
        let mut pushed = 0.0;
        let mut k = 0;
        while k < self.pieces.len() {
            let first = k;
            let mut end = self.pieces[k].x;
            let follows = |k: usize, end: f64| {
                let next = self.pieces.get(k);
                // The first one always belongs to it, whatever its place.
                next.filter(|p| k == first || (p.x - end).abs() < 0.01)
            };
            while let Some(p) = follows(k, end) {
                end = p.x + p.width;
                k += 1;
            }
            let last = k == self.pieces.len();
            let parts = in_sight(&self.pieces[first..k], para.rtl, last, extra > 0.0);
            let wides: Vec<f64> = parts
                .iter()
                .map(|p| {
                    width_of(&para.spans[p.span], &p.text)
                        + extra * p.text.matches(' ').count() as f64
                })
                .collect();
            let all: f64 = wides.iter().sum();
            let mut x = left_of(self.pieces[first].x + pushed, all);
            for (p, wide) in parts.iter().zip(wides) {
                let span = &para.spans[p.span];
                whole &= board.span(m, span, &p.text, (x, base), extra);
                x += wide;
            }
            pushed += all - (end - self.pieces[first].x);
            pushed = if extra > 0.0 { pushed } else { 0.0 };
        }
        whole
    }
}

/// Puts the words of a line in the order in which they are seen, from left
/// to right. `apart` keeps the words of text from right to left apart, which
/// spaces that grow ask for.
fn in_sight(pieces: &[Piece], rtl: bool, last: bool, apart: bool) -> Vec<Stretch> {
    let mut line = String::new();
    // Where the text of each span ends.
    let mut ends: Vec<(usize, usize)> = Vec::new();
    for p in pieces {
        line.push_str(&p.text);
        match ends.last_mut() {
            Some((span, end)) if *span == p.span => *end = line.len(),
            _ => ends.push((p.span, line.len())),
        }
    }
    if last {
        line.truncate(line.trim_end_matches(' ').len());
    }
    if line.is_empty() {
        return Vec::new();
    }
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    let info = ParagraphBidiInfo::new(&line, Some(base));
    let (levels, runs) = info.visual_runs(0..line.len());
    let mut out = Vec::new();
    for run in runs {
        let back = levels.get(run.start).is_some_and(|l| l.is_rtl());
        let from = out.len();
        let mut at = run.start;
        while at < run.end {
            let k = ends.partition_point(|(_, e)| *e <= at);
            let Some((span, end)) = ends.get(k).copied() else {
                break;
            };
            let mut stop = end.min(run.end);
            if back && apart {
                // A word, or the spaces between two.
                let rest = &line[at..stop];
                let space = rest.starts_with(' ');
                stop = rest.find(|c| (c == ' ') != space).map_or(stop, |i| at + i);
            }
            let mut text = line[at..stop].to_owned();
            if back && !text.trim().is_empty() {
                text.insert(0, RIGHT_TO_LEFT);
            }
            out.push(Stretch { span, text });
            at = stop;
        }
        if back {
            out[from..].reverse();
        }
    }
    out
}

impl Laid {
    /// Draws the lines into a frame, from one column to the next. Returns
    /// whether every character was there.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        board: &mut Board,
        m: &Matrix,
        paras: &[Para],
        frame: (f64, f64, f64, f64),
        anchor: Anchor,
        columns: (usize, f64),
        narrow: bool,
    ) -> bool {
        let (left, top, width, height) = frame;
        let (count, gap) = columns;
        // The columns the lines fall into.
        let mut starts = vec![0usize];
        let mut tall = vec![0.0_f64];
        for (i, row) in self.rows.iter().enumerate() {
            let h = row.before + row.height;
            let used = tall.last().copied().unwrap_or(0.0);
            if starts.len() < count && used > 0.0 && used + h > height + 0.5 {
                starts.push(i);
                tall.push(h - row.before);
            } else if let Some(t) = tall.last_mut() {
                *t += h;
            }
        }
        let used = tall.iter().copied().fold(0.0, f64::max);
        let begin = top
            + match anchor {
                Anchor::Top => 0.0,
                Anchor::Middle => (height - used) / 2.0,
                Anchor::Bottom => height - used,
            };
        // A block that is anchored in the middle keeps its own width.
        let (left, width) = if narrow {
            (left + (width - self.width) / 2.0, self.width)
        } else {
            (left, width)
        };
        let mut whole = true;
        let mut column = 0usize;
        let mut y = begin;
        for (i, row) in self.rows.iter().enumerate() {
            if board.canvas.late() {
                break;
            }
            let new = starts.get(column + 1) == Some(&i);
            if new {
                column += 1;
                y = begin;
            }
            let x = left + column as f64 * (width + gap);
            if !new {
                y += row.before;
            }
            let para = &paras[row.para];
            let room = width - para.margin - para.right;
            let free = room - row.wide;
            let spaces: usize = row
                .pieces
                .iter()
                .map(|p| p.text.matches(' ').count())
                .sum::<usize>()
                .saturating_sub(
                    row.pieces
                        .last()
                        .map_or(0, |l| l.text.len() - l.text.trim_end_matches(' ').len()),
                );
            let (shift, extra) = match para.align {
                Align::Left => (0.0, 0.0),
                Align::Center => (free / 2.0, 0.0),
                Align::Right => (free, 0.0),
                Align::Justify if row.last || spaces == 0 || free < 0.0 => {
                    (if para.rtl { free } else { 0.0 }, 0.0)
                }
                Align::Justify => (0.0, free / spaces as f64),
            };
            let high = if self.back {
                2.0 * top + height - y - row.height
            } else {
                y
            };
            let base = high + row.base;
            if let Some(kept) = &mut board.kept {
                let first = row.bullet.unwrap_or(0.0).min(0.0);
                let (from, wide) = if para.rtl {
                    (x + para.right + shift, row.wide - first)
                } else {
                    (x + para.margin + shift + first, row.wide - first)
                };
                let wide = if extra > 0.0 { room - first } else { wide };
                kept.rows.push(RowAt {
                    frame: [from, base - row.up, wide, row.tall],
                    base,
                    align: para.align,
                    drop: row.tall * (DESCENT / 1.2),
                });
            }
            if para.rtl || row.pieces.iter().any(|p| turns(&p.text)) {
                let edge = if para.rtl {
                    // The margin of such a paragraph is at its right.
                    x + para.right + shift + row.wide + if extra > 0.0 { free } else { 0.0 }
                } else {
                    x + para.margin + shift
                };
                whole &= row.both_ways(board, m, para, (edge, base), extra);
                y += row.height;
                continue;
            }
            let origin = x + para.margin + shift;
            if let (Some(b), Some(at)) = (&para.bullet, row.bullet) {
                whole &= board.span(m, b, &b.text, (origin + at, base), 0.0);
            }
            let mut pushed = 0.0;
            let mut k = 0;
            while k < row.pieces.len() {
                // Words of one span are drawn together.
                let first = &row.pieces[k];
                let mut text = first.text.clone();
                let mut end = first.x + first.width;
                k += 1;
                while let Some(next) = row.pieces.get(k)
                    && next.span == first.span
                    && (next.x - end).abs() < 0.01
                {
                    text.push_str(&next.text);
                    end = next.x + next.width;
                    k += 1;
                }
                if k == row.pieces.len() {
                    text.truncate(text.trim_end_matches(' ').len());
                }
                let span = &para.spans[first.span];
                whole &= board.span(m, span, &text, (origin + first.x + pushed, base), extra);
                pushed += extra * text.matches(' ').count() as f64;
            }
            y += row.height;
        }
        whole
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn span(text: &str) -> Span {
        Span {
            text: text.into(),
            size: 10.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: [0, 0, 0, 255],
            highlight: None,
            raise: 0.0,
            tracking: 0.0,
            face: Face::ARIAL,
            edge: None,
            fancy: None,
            upright: Upright::None,
            formula: None,
            picture: None,
            gap: None,
        }
    }

    fn para(spans: Vec<Span>) -> Para {
        Para {
            spans,
            bullet: None,
            align: Align::Left,
            rtl: false,
            margin: 0.0,
            right: 0.0,
            indent: 0.0,
            leading: Space::Share(1.0),
            before: Space::Points(0.0),
            after: Space::Points(0.0),
            tabs: vec![],
            size: 10.0,
            face: Face::ARIAL,
            upright: Upright::None,
        }
    }

    fn lines(laid: &Laid) -> Vec<String> {
        laid.rows
            .iter()
            .map(|r| r.pieces.iter().map(|p| p.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn lines_break_at_spaces_and_not_within_words() {
        let p = [para(vec![span("one two three four")])];
        assert_eq!(
            lines(&lay(&p, Some(45.0), 1.0, 0.0)),
            ["one two ", "three four"]
        );
        // A word made of two spans stays whole.
        let p = [para(vec![span("aaaa bbb"), span("ccc ddd")])];
        assert_eq!(
            lines(&lay(&p, Some(45.0), 1.0, 0.0)),
            ["aaaa ", "bbbccc ", "ddd"]
        );
        let p = [para(vec![span("a\nb\n")])];
        assert_eq!(lines(&lay(&p, Some(45.0), 1.0, 0.0)), ["a", "b", ""]);
        assert_eq!(lines(&lay(&p, None, 1.0, 0.0)).len(), 3);
    }

    #[test]
    fn long_words_are_cut_and_nothing_is_lost() {
        let word = "x".repeat(50);
        let p = [para(vec![span(&word)])];
        let laid = lay(&p, Some(30.0), 1.0, 0.0);
        assert!(laid.rows.len() > 5);
        assert_eq!(lines(&laid).concat(), word);
        // Even where there is no room at all.
        let laid = lay(&p, Some(0.0), 1.0, 0.0);
        assert_eq!(lines(&laid).concat(), word);
    }

    #[test]
    fn very_long_text_ends_and_says_so() {
        let word = "x".repeat(MAX_CHARS - 10);
        let p = [
            para(vec![span(&word), span(" and more than that")]),
            para(vec![span("a")]),
        ];
        let start = std::time::Instant::now();
        let laid = lay(&p, Some(20.0), 1.0, 0.0);
        assert!(laid.cut && lines(&laid).concat().len() < MAX_CHARS + 20);
        assert!(start.elapsed().as_secs() < 20);
        assert!(!lay(&p[1..], Some(20.0), 1.0, 0.0).cut);
        // A line longer than what is drawn in one go is there to its end.
        let mut c = Canvas::new(400, 20);
        let many = "n".repeat(MAX_RUN * 2);
        let m = Matrix::scale(390.0 / width(&span(&many), &many), 1.0);
        assert!(draw_span(&mut c, &m, &span(&many), &many, (0.0, 15.0), 0.0));
        let dark = |x: usize| (0..20).any(|y| c.data[(y * 400 + x) * 4] < 200);
        assert!(dark(5) && dark(200) && dark(385) && !dark(395));
    }

    #[test]
    fn letters_may_be_outlines_alone() {
        let mut c = Canvas::new(60, 60);
        let mut s = span("I");
        (s.size, s.color, s.edge) = (60.0, [0; 4], Some((2.0, [200, 0, 0, 255])));
        draw_span(&mut c, &Matrix::ONE, &s, "I", (10.0, 55.0), 0.0);
        let red = c
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] < 100)
            .count();
        assert!((100..500).contains(&red), "{red}");
    }

    #[test]
    fn text_from_right_to_left_is_seen_in_its_order() {
        let piece = |span: usize, text: &str| Piece {
            span,
            text: text.into(),
            x: 0.0,
            width: 0.0,
        };
        let seen = |pieces: &[Piece], rtl: bool, apart: bool| -> Vec<String> {
            in_sight(pieces, rtl, true, apart)
                .into_iter()
                .map(|s| s.text.replace(RIGHT_TO_LEFT, ""))
                .collect()
        };
        let mixed = [
            piece(0, "אב "),
            piece(0, "12 "),
            piece(1, "abc "),
            piece(1, "גד "),
        ];
        assert_eq!(seen(&mixed, true, false), [" גד", "abc", " ", "12", "אב "]);
        assert_eq!(
            seen(&[piece(0, "אב גד הו")], true, true),
            ["הו", " ", "גד", " ", "אב"]
        );
        assert_eq!(
            seen(&[piece(0, "see אב now")], false, false),
            ["see ", "אב", " now"]
        );
        // It is drawn at the right of its frame, and the bullet behind it.
        let mut p = para(vec![span("אבג")]);
        (p.rtl, p.align, p.margin, p.indent) = (true, Align::Right, 20.0, -15.0);
        p.bullet = Some(span("-"));
        let p = [p];
        let mut c = Canvas::new(200, 30);
        let laid = lay(&p, Some(200.0), 1.0, 0.0);
        laid.draw(
            &mut Board {
                canvas: &mut c,
                kept: None,
                gaps: None,
            },
            &Matrix::ONE,
            &p,
            (0.0, 0.0, 200.0, 30.0),
            Anchor::Top,
            (1, 0.0),
            false,
        );
        let dark =
            |a: usize, b: usize| (a..b).any(|x| (0..30).any(|y| c.data[(y * 200 + x) * 4] < 150));
        assert!(dark(150, 180) && dark(185, 200) && !dark(0, 140) && !dark(181, 189));
    }

    #[test]
    fn characters_the_font_lacks_are_boxes() {
        let mut c = Canvas::new(100, 30);
        let s = span("日本");
        assert!(!draw_span(
            &mut c,
            &Matrix::ONE,
            &s,
            "日本",
            (5.0, 20.0),
            0.0
        ));
        assert!((width(&s, "日本") - 20.0).abs() < 1.0e-9);
    }
}
