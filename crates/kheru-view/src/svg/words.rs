//! Text of SVG pictures: where every letter stands.

use std::rc::Rc;

use kheru_ooxml::xml::Node;

use super::path::{self, Numbers};
use super::style::{Style, length};
use super::{Painter, SVG_NS};
use crate::canvas::{Matrix, Outline, Step};
use crate::text::{self, Span};

/// The most characters of one text.
const MAX_CHARS: usize = 50_000;

/// A character and what is said about its place.
#[derive(Debug, Clone, Copy, Default)]
struct Letter {
    sign: char,
    /// Which of the styles it has.
    style: usize,
    x: Option<f64>,
    y: Option<f64>,
    dx: Option<f64>,
    dy: Option<f64>,
    turn: Option<f64>,
    /// Which of the lines it stands on.
    line: Option<usize>,
}

/// The way text goes along.
pub struct Way {
    points: Vec<(f64, f64)>,
    /// How far each of them is from the first.
    far: Vec<f64>,
}

/// A line text stands on, and where on it the text begins.
struct Rail {
    way: Rc<Way>,
    start: f64,
}

impl Way {
    fn new(points: Vec<(f64, f64)>) -> Self {
        let mut sum = 0.0;
        let mut at = points.first().copied().unwrap_or_default();
        let next = |p: &(f64, f64)| {
            sum += (p.0 - at.0).hypot(p.1 - at.1);
            at = *p;
            sum
        };
        let far = points.iter().map(next).collect();
        Self { points, far }
    }

    fn length(&self) -> f64 {
        self.far.last().copied().unwrap_or(0.0)
    }

    /// A place on the line, and its direction in degrees.
    fn at(&self, far: f64) -> Option<(f64, f64, f64)> {
        if !(0.0..=self.length()).contains(&far) {
            return None;
        }
        // The first piece that is not over before, and has a length.
        let end = self.far.partition_point(|f| *f < far).max(1);
        let end = end + self.far[end..].partition_point(|f| *f <= self.far[end - 1]);
        let (a, b) = (self.points.get(end - 1)?, self.points.get(end)?);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (far - self.far[end - 1]) / (self.far[end] - self.far[end - 1]);
        Some((a.0 + dx * t, a.1 + dy * t, dy.atan2(dx).to_degrees()))
    }
}

#[derive(Default)]
struct Text<'a> {
    letters: Vec<Letter>,
    styles: Vec<Style<'a>>,
    rails: Vec<Rail>,
}

fn span(style: &Style) -> Span {
    Span {
        text: String::new(),
        size: style.size,
        bold: style.bold,
        italic: style.italic,
        underline: false,
        strike: false,
        color: [0, 0, 0, 255],
        highlight: None,
        raise: 0.0,
        tracking: style.tracking,
        face: style.face.clone(),
        edge: None,
        fancy: None,
        upright: crate::text::Upright::None,
        formula: None,
        picture: None,
        gap: None,
    }
}

impl<'a> Painter<'a, '_> {
    /// The outlines of a text, each with the style it is drawn in.
    pub fn words(&mut self, at: usize, style: &Style<'a>) -> Vec<(Outline, Style<'a>)> {
        let mut text = Text::default();
        self.gather(at, style, None, &mut text);
        // White space at the end is not shown.
        while text
            .letters
            .last()
            .is_some_and(|l| l.sign == ' ' && !text.styles[l.style].keep_space)
        {
            text.letters.pop();
        }
        self.set(&text)
    }

    /// Collects the letters of an element and all within.
    fn gather(&mut self, at: usize, style: &Style<'a>, line: Option<usize>, text: &mut Text<'a>) {
        let book = self.book;
        let begin = text.letters.len();
        let own = text.styles.len();
        text.styles.push(style.clone());
        let mut below = book.nodes[at].below.iter();
        for node in &book.nodes[at].el.children {
            match node {
                Node::Text(t) => {
                    for c in t.chars() {
                        if text.letters.len() >= MAX_CHARS {
                            self.note("the end of a very long text");
                            break;
                        }
                        let sign = match c {
                            // Without `preserve` a new line is nothing.
                            '\n' | '\r' if !style.keep_space => {
                                if c == '\r' {
                                    continue;
                                }
                                ' '
                            }
                            c if c.is_ascii_whitespace() => ' ',
                            c => c,
                        };
                        let double = text.letters.last().is_none_or(|l| l.sign == ' ');
                        if sign == ' ' && double && !style.keep_space {
                            continue;
                        }
                        text.letters.push(Letter {
                            sign,
                            style: own,
                            line,
                            ..Letter::default()
                        });
                    }
                }
                Node::Element(e) if &*e.ns == SVG_NS => {
                    let Some(child) = below.next().copied() else {
                        continue;
                    };
                    let name = e.local();
                    if !matches!(name, "tspan" | "textPath") {
                        continue;
                    }
                    let (s, own) = book.style(child, style);
                    if own.gone {
                        continue;
                    }
                    if let Some(what) = own.strange {
                        self.note(what);
                    }
                    let mut line = line;
                    if name == "textPath" {
                        let Some(rail) = self.rail(child, &s) else {
                            continue;
                        };
                        line = Some(text.rails.len());
                        text.rails.push(rail);
                    }
                    self.deeper(|p| p.gather(child, &s, line, text));
                }
                Node::Element(_) => {}
            }
        }
        self.places(at, style, &mut text.letters[begin..]);
    }

    /// Notes the places an element gives its letters, unless one within
    /// said so before.
    fn places(&self, at: usize, style: &Style, letters: &mut [Letter]) {
        let el = self.book.nodes[at].el;
        let (w, h) = style.view;
        let list = |name: &str, base: f64| -> Vec<f64> {
            let words = el.attr(name).unwrap_or_default();
            let words = words.split(|c: char| c == ',' || c.is_whitespace());
            let words = words.filter(|t| !t.is_empty());
            words.map_while(|t| length(t, base, style.size)).collect()
        };
        for (l, v) in letters.iter_mut().zip(list("x", w)) {
            l.x = l.x.or(Some(v));
        }
        for (l, v) in letters.iter_mut().zip(list("y", h)) {
            l.y = l.y.or(Some(v));
        }
        for (l, v) in letters.iter_mut().zip(list("dx", w)) {
            l.dx = l.dx.or(Some(v));
        }
        for (l, v) in letters.iter_mut().zip(list("dy", h)) {
            l.dy = l.dy.or(Some(v));
        }
        let turns = list("rotate", 1.0);
        if let Some(last) = turns.last().copied() {
            let all = turns.into_iter().chain(std::iter::repeat(last));
            for (l, v) in letters.iter_mut().zip(all) {
                l.turn = l.turn.or(Some(v));
            }
        }
    }

    /// The line a `textPath` names.
    fn rail(&mut self, at: usize, style: &Style<'a>) -> Option<Rail> {
        let book = self.book;
        let target = book.target(at)?;
        // Many texts may stand on the same line.
        let known = book.ways.borrow().get(&target).cloned();
        let way = known.unwrap_or_else(|| {
            let way = self.way(target).map(Rc::new);
            book.ways.borrow_mut().insert(target, way.clone());
            way
        })?;
        let length_of = way.length();
        let mut start = 0.0;
        if let Some(text) = book.get(at, "startOffset") {
            start = length(text, length_of, style.size).unwrap_or(0.0);
            // A `pathLength` has its own measure.
            let said = book
                .get(target, "pathLength")
                .and_then(|v| Numbers::new(v).number().filter(|v| *v > 0.0));
            if let Some(said) = said.filter(|_| !text.ends_with('%')) {
                start *= length_of / said;
            }
        }
        Some(Rail { way, start })
    }

    fn way(&mut self, target: usize) -> Option<Way> {
        let book = self.book;
        let shape = self.outline(target, &book.natural(target))?;
        let m = book.get(target, "transform").and_then(path::matrix);
        let outline = shape.outline.moved(&m.unwrap_or(Matrix::ONE));
        let points = flat(&outline, book.points.get());
        if points.is_none() {
            self.note("text along a very long line");
        }
        let points = points?;
        book.points.set(book.points.get() - points.len());
        Some(Way::new(points))
    }

    /// Sets the letters one after the other.
    fn set(&mut self, text: &Text<'a>) -> Vec<(Outline, Style<'a>)> {
        let mut out: Vec<(Outline, Style<'a>)> = Vec::new();
        let letters = &text.letters;
        let mut whole = true;
        let mut pen = (0.0, 0.0);
        let mut from = 0;
        while from < letters.len() {
            if self.late() {
                break;
            }
            // A chunk goes up to the next letter with a place of its own.
            let first = letters[from];
            let more = letters[from + 1..]
                .iter()
                .position(|l| l.x.is_some() || l.y.is_some() || l.line != first.line);
            let to = more.map_or(letters.len(), |n| from + 1 + n);
            let chunk = &letters[from..to];
            from = to;
            // Letters of one style that follow each other are set together.
            let mut runs: Vec<(usize, usize, f64)> = Vec::new();
            for (i, l) in chunk.iter().enumerate() {
                let alone = first.line.is_some()
                    || l.dx.is_some_and(|v| v != 0.0)
                    || l.dy.is_some_and(|v| v != 0.0)
                    || l.turn.is_some_and(|t| t != 0.0);
                let same = i > 0
                    && chunk[i - 1].style == l.style
                    && chunk[i - 1].turn.is_none_or(|t| t == 0.0);
                match runs.last_mut() {
                    Some(r) if same && !alone => r.1 = i + 1,
                    _ => runs.push((i, i + 1, 0.0)),
                }
            }
            let word = |r: &(usize, usize, f64)| -> String {
                chunk[r.0..r.1].iter().map(|l| l.sign).collect()
            };
            let mut wide = 0.0;
            for r in &mut runs {
                if self.late() {
                    return out;
                }
                r.2 = text::width(&span(&text.styles[chunk[r.0].style]), &word(r));
                wide += r.2 + chunk[r.0].dx.unwrap_or(0.0);
            }
            let anchor = text.styles[first.style].anchor;
            let rail = first.line.map(|n| &text.rails[n]);
            if let Some(rail) = rail {
                // Along a line only the way counts.
                pen = (rail.start + first.x.unwrap_or(0.0), 0.0);
            } else {
                pen = (first.x.unwrap_or(pen.0), first.y.unwrap_or(pen.1));
            }
            pen.0 -= wide * anchor;
            for r in &runs {
                if self.late() {
                    return out;
                }
                let head = chunk[r.0];
                let style = &text.styles[head.style];
                pen = (
                    pen.0 + head.dx.unwrap_or(0.0),
                    pen.1 + head.dy.unwrap_or(0.0),
                );
                let down = style.drop * style.size + style.shift;
                let place = match rail {
                    Some(rail) => {
                        let middle = rail.way.at(pen.0 + r.2 / 2.0);
                        middle.map(|(x, y, turn)| {
                            Matrix::shift(x, y)
                                .then_inner(Matrix::turn(turn, 0.0, 0.0))
                                .then_inner(Matrix::shift(-r.2 / 2.0, pen.1))
                        })
                    }
                    None => Some(Matrix::shift(pen.0, pen.1)),
                };
                pen.0 += r.2;
                let Some(mut place) = place else { continue };
                if let Some(turn) = head.turn {
                    place = place.then_inner(Matrix::turn(turn, 0.0, 0.0));
                }
                if style.hidden || style.size <= 0.0 {
                    continue;
                }
                let (mut outline, all) = text::outline(&span(style), &word(r), 0.0, down, 0.0);
                whole &= all;
                let thick = style.size * 0.06;
                let wide = r.2 - style.tracking;
                let mut bar = |y: f64| {
                    // The same way round as the letters, which may lie over it.
                    outline.figure(&[
                        (0.0, down + y),
                        (wide, down + y),
                        (wide, down + y + thick),
                        (0.0, down + y + thick),
                    ]);
                };
                if style.underline {
                    bar(style.size * 0.1);
                }
                if style.strike {
                    bar(-style.size * 0.3);
                }
                let outline = outline.moved(&place);
                match out.last_mut() {
                    // Gradients go over a text of one style as a whole.
                    Some((o, _)) if r.0 > 0 && chunk[r.0 - 1].style == head.style => {
                        o.0.extend(outline.0);
                    }
                    _ => out.push((outline, style.clone())),
                }
            }
        }
        if !whole {
            self.note("letters that are missing in the font");
        }
        out
    }
}

/// The points of the first figure of an outline, its curves in fine pieces.
/// Nothing, if there are more of them than there may be.
fn flat(outline: &Outline, most: usize) -> Option<Vec<(f64, f64)>> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for s in &outline.0 {
        if out.len() + 32 > most {
            return None;
        }
        let at = out.last().copied().unwrap_or((0.0, 0.0));
        match *s {
            Step::Move(x, y) if out.is_empty() => out.push((x, y)),
            Step::Move(..) => break,
            Step::Line(x, y) => out.push((x, y)),
            Step::Cubic(a, b, c, d, x, y) => out.extend((1..=32).map(|i| {
                let t = f64::from(i) / 32.0;
                let r = 1.0 - t;
                let on = |p: f64, q: f64, s: f64, u: f64| {
                    r * r * r * p + 3.0 * r * r * t * q + 3.0 * r * t * t * s + t * t * t * u
                };
                (on(at.0, a, c, x), on(at.1, b, d, y))
            })),
            Step::Quad(.., x, y) => out.push((x, y)),
            Step::Close => {
                let first = out.first().copied();
                out.extend(first);
            }
        }
    }
    Some(out)
}
