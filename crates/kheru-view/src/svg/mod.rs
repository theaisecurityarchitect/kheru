//! Draws SVG pictures.
//!
//! What may be in one is checked before ([`kheru_ooxml::svg::check`]): only
//! what draws, and nothing that stands for millions of shapes. Here the
//! time, the memory and the depth are limited as well; what is left out for
//! that, or is not drawn as it should be, is told.

mod css;
mod filter;
mod path;
mod rare;
mod steps;
mod style;
mod surface;
mod words;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use iteru::geom::Color;
use kheru_ooxml::xml::{self, Element};
use kheru_ooxml::{Limits, image};
use zeno::{Fill as Rule, Join};

use crate::canvas::{Canvas, Cover, Matrix, Outline, Pen};
use crate::pixels::Pixels;
use css::{Property, Sheet};
use path::{Shape, bounds, fit};
use style::{Other, Own, Spec, Style, length, share};
use surface::{Blend, Ink, Room, Spread, Surface};

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

/// How deep elements are drawn within each other, with all that is used.
const MAX_DEPTH: usize = 160;
/// The most sheets in memory at a time.
const MAX_SHEETS: usize = 24;
/// The longest side of a tile in pixels.
const MAX_TILE: f64 = 2048.0;
/// The most pixels of pictures inside of one SVG.
const MAX_INNER: u64 = 64_000_000;
/// The most dots the steps of a filter keep at a time.
const MAX_FILMS: usize = 24_000_000;
/// How far a chain of elements that refer to each other is followed.
const MAX_CHAIN: usize = 16;
/// The most dots of all sheets and tiles that are there at a time.
const MAX_DOTS: usize = if cfg!(test) { 12_000_000 } else { 64_000_000 };
/// The most properties of all elements.
const MAX_PROPS: usize = if cfg!(test) { 200_000 } else { 2_000_000 };
/// The most points of all lines that text stands on.
const MAX_POINTS: usize = 1_000_000;
/// The longest line, in pixels, that is drawn before it is distorted.
const MAX_PLAIN: f64 = 30_000.0;

struct Node<'a> {
    el: &'a Element,
    around: Option<usize>,
    below: Vec<usize>,
    props: OnceCell<Vec<Property<'a>>>,
}

/// The elements of a picture.
struct Book<'a> {
    nodes: Vec<Node<'a>>,
    ids: HashMap<&'a str, usize>,
    sheet: &'a Sheet,
    view: (f64, f64),
    /// How many more properties there may be.
    room: Cell<usize>,
    /// The lines text stands on, and how many more points they may have.
    ways: RefCell<HashMap<usize, Option<Rc<words::Way>>>>,
    points: Cell<usize>,
}

impl<'a> Book<'a> {
    fn new(root: &'a Element, sheet: &'a Sheet, view: (f64, f64)) -> Self {
        let node = |el, around| Node {
            el,
            around,
            below: Vec::new(),
            props: OnceCell::new(),
        };
        let mut nodes = vec![node(root, None)];
        let mut ids = HashMap::new();
        let mut at = 0;
        while at < nodes.len() {
            let el = nodes[at].el;
            if let Some(id) = el.attr("id") {
                ids.entry(id.trim()).or_insert(at);
            }
            for child in el.elements().filter(|c| &*c.ns == SVG_NS) {
                let new = nodes.len();
                nodes.push(node(child, Some(at)));
                nodes[at].below.push(new);
            }
            at += 1;
        }
        Self {
            nodes,
            ids,
            sheet,
            view,
            room: Cell::new(MAX_PROPS),
            ways: RefCell::default(),
            points: Cell::new(MAX_POINTS),
        }
    }

    fn name(&self, at: usize) -> &'a str {
        self.nodes[at].el.local()
    }

    fn props(&self, at: usize) -> &[Property<'a>] {
        self.nodes[at].props.get_or_init(|| {
            let mut chain = Vec::new();
            let mut next = self.nodes[at].around;
            while let Some(n) = next {
                chain.push(self.nodes[n].el);
                next = self.nodes[n].around;
            }
            let sheet: &'a Sheet = self.sheet;
            let mut out = sheet.properties(self.nodes[at].el, &|i| chain.get(i).copied());
            // Those that count most stand at the end.
            let room = self.room.get();
            if out.len() > room {
                out.drain(..out.len() - room);
            }
            out.shrink_to_fit();
            self.room.set(room - out.len());
            out
        })
    }

    /// A property or an attribute.
    fn get(&self, at: usize, name: &str) -> Option<&'a str> {
        let found = self.props(at).iter().rev().find(|p| p.0 == name);
        found.map(|p| p.1)
    }

    fn style(&self, at: usize, outer: &Style<'a>) -> (Style<'a>, Own<'a>) {
        let (mut s, own) = outer.with(self.props(at));
        match self.nodes[at]
            .el
            .attr_ns("http://www.w3.org/XML/1998/namespace", "space")
        {
            Some("preserve") => s.keep_space = true,
            Some(_) => s.keep_space = false,
            None => {}
        }
        (s, own)
    }

    /// The style an element has where it stands, not where it is used.
    fn natural(&self, at: usize) -> Style<'a> {
        let mut chain = vec![at];
        while let Some(n) = chain.last().and_then(|n| self.nodes[*n].around) {
            chain.push(n);
        }
        let first = Style::new(self.view);
        chain.iter().rev().fold(first, |s, n| self.style(*n, &s).0)
    }

    fn href(&self, at: usize) -> Option<&'a str> {
        let el = self.nodes[at].el;
        el.attr("href")
            .or_else(|| el.attr_ns(XLINK_NS, "href"))
            .or_else(|| el.attr_ns(SVG_NS, "href"))
            .map(str::trim)
    }

    fn target(&self, at: usize) -> Option<usize> {
        self.ids.get(self.href(at)?.strip_prefix('#')?).copied()
    }

    fn find(&self, id: &str, name: &str) -> Option<usize> {
        let at = *self.ids.get(id)?;
        (self.name(at) == name).then_some(at)
    }

    /// The element and those it takes after, the nearest first.
    fn chain(&self, at: usize) -> Vec<usize> {
        let mut out = vec![at];
        while let Some(next) = out.last().and_then(|n| self.target(*n)) {
            if out.len() >= MAX_CHAIN || out.contains(&next) {
                break;
            }
            out.push(next);
        }
        out
    }

    /// What the first of a chain says that says it at all.
    fn said(&self, chain: &[usize], name: &str) -> Option<&'a str> {
        chain.iter().find_map(|at| self.get(*at, name))
    }

    /// A length of an element.
    fn long(&self, at: usize, name: &str, base: f64, style: &Style) -> Option<f64> {
        length(self.get(at, name)?, base, style.size)
    }

    fn view_box(&self, at: usize) -> Option<[f64; 4]> {
        let n = path::numbers(self.nodes[at].el.attr("viewBox")?);
        let v: [f64; 4] = n.try_into().ok()?;
        (v[2] > 0.0 && v[3] > 0.0).then_some(v)
    }

    fn aspect(&self, at: usize) -> Option<&'a str> {
        self.nodes[at].el.attr("preserveAspectRatio")
    }
}

/// The box of an element, if shares of it are asked for.
type Area = [f64; 4];

/// Draws onto sheets of one size.
struct Painter<'a, 'b> {
    book: &'b Book<'a>,
    canvas: Canvas,
    spare: Vec<Surface>,
    notes: &'b mut Vec<&'static str>,
    tiles: Vec<(usize, [u64; 10], Rc<Surface>)>,
    pictures: &'b mut HashMap<usize, Option<Rc<Pixels>>>,
    inner: &'b mut u64,
    depth: usize,
    sheets: usize,
    /// How many more dots sheets and tiles may have.
    room: &'b Room,
    /// Whether only what is covered counts, for a cut.
    cutting: bool,
    /// Pixels for a unit of the whole picture.
    unit: f64,
}

fn frame_of(e: &Style, at: usize, book: &Book) -> Area {
    let long = |name, base, usual| book.long(at, name, base, e).unwrap_or(usual);
    let (w, h) = e.view;
    [
        long("x", w, 0.0),
        long("y", h, 0.0),
        long("width", w, w).max(0.0),
        long("height", h, h).max(0.0),
    ]
}

fn around(b: Area) -> Outline {
    Outline::rect(b[0], b[1], b[2] - b[0], b[3] - b[1])
}

fn join(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

/// The matrix from shares of a box to its measures.
fn shares_of(b: Area) -> Matrix {
    Matrix([b[2] - b[0], 0.0, 0.0, b[3] - b[1], b[0], b[1]])
}

fn rgba(c: Color) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

impl<'a> Painter<'a, '_> {
    fn note(&mut self, what: &'static str) {
        if !self.notes.contains(&what) {
            self.notes.push(what);
        }
    }

    fn late(&mut self) -> bool {
        let late = self.canvas.late();
        if late {
            self.note("what took too long to draw");
        }
        late
    }

    fn sheet(&mut self) -> Surface {
        self.sheets += 1;
        self.spare
            .pop()
            .unwrap_or_else(|| self.room.sheet(self.canvas.width, self.canvas.height))
    }

    /// Whether there may be another sheet.
    fn has_room(&mut self) -> bool {
        let dots = self.canvas.width * self.canvas.height;
        let fine = self.sheets < MAX_SHEETS && (!self.spare.is_empty() || self.room.has(dots));
        if !fine {
            self.note("effects within too many other effects");
        }
        fine
    }

    fn give_back(&mut self, mut sheet: Surface) {
        sheet.clear();
        self.sheets -= 1;
        self.spare.push(sheet);
    }

    /// Goes one level deeper, if that is not too deep.
    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.depth >= MAX_DEPTH {
            self.note("what lies too deep within other parts");
            return None;
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        Some(out)
    }

    /// Draws something by itself and lays it over the rest, cut off at a
    /// cover if there is one.
    fn layer(
        &mut self,
        to: &mut Surface,
        draw: impl FnOnce(&mut Self, &mut Surface),
        finish: impl FnOnce(&mut Self, &mut Surface),
        opacity: f64,
        blend: Blend,
    ) {
        if !self.has_room() {
            draw(self, to);
            return;
        }
        let mut sheet = self.sheet();
        draw(self, &mut sheet);
        finish(self, &mut sheet);
        to.lay(&sheet, opacity, blend);
        self.give_back(sheet);
    }

    /// Draws something that ends at a frame.
    fn within(
        &mut self,
        frame: Area,
        m: &Matrix,
        to: &mut Surface,
        draw: impl FnOnce(&mut Self, &mut Surface),
    ) {
        let outline = around(frame);
        // A frame around the whole sheet cuts nothing off.
        let straight = m.0[1] == 0.0 && m.0[2] == 0.0;
        if straight
            && bounds(&outline.moved(m)).is_some_and(|b| {
                b[0] <= 0.01
                    && b[1] <= 0.01
                    && b[2] >= self.canvas.width as f64 - 0.01
                    && b[3] >= self.canvas.height as f64 - 0.01
            })
        {
            draw(self, to);
            return;
        }
        let cover = self.canvas.cover(&outline, m, None);
        if cover.is_none() {
            return;
        }
        self.layer(
            to,
            draw,
            |_, sheet| sheet.keep_cover(cover.as_ref()),
            1.0,
            Blend::Normal,
        );
    }

    /// Draws an element within one of this style.
    fn draw(&mut self, at: usize, outer: &Style<'a>, m: Matrix, to: &mut Surface) {
        if matches!(
            self.book.name(at),
            "defs"
                | "symbol"
                | "clipPath"
                | "mask"
                | "marker"
                | "pattern"
                | "linearGradient"
                | "radialGradient"
                | "filter"
                | "style"
                | "title"
                | "desc"
                | "metadata"
                | "view"
        ) || self.late()
        {
            return;
        }
        let (style, own) = self.book.style(at, outer);
        if own.gone {
            return;
        }
        if let Some(what) = own.strange {
            self.note(what);
        }
        let m = m.then_inner(own.m);
        if m.inverse().is_none() {
            return;
        }
        self.deeper(|p| p.element(at, &style, &own, m, to));
    }

    fn element(
        &mut self,
        at: usize,
        style: &Style<'a>,
        own: &Own<'a>,
        m: Matrix,
        to: &mut Surface,
    ) {
        // A name that leads nowhere changes nothing, but for a filter:
        // what has one that is not there is not shown.
        let find = |id: Option<&str>, name| id.and_then(|id| self.book.find(id, name));
        let clip = find(own.clip, "clipPath");
        let (mask, filter, opacity, blend) = if self.cutting {
            (None, None, 1.0, Blend::Normal)
        } else {
            (
                find(own.mask, "mask"),
                find(own.filter, "filter"),
                own.opacity,
                own.blend,
            )
        };
        if own.filter.is_some() && filter.is_none() && !self.cutting {
            return;
        }
        if clip.is_none()
            && mask.is_none()
            && filter.is_none()
            && blend == Blend::Normal
            && opacity >= 1.0
        {
            self.inside(at, style, own, m, to);
            return;
        }
        if opacity <= 0.0 {
            return;
        }
        let area = if clip.is_some() || mask.is_some() || filter.is_some() {
            self.area(at, style, Matrix::ONE)
        } else {
            None
        };
        self.layer(
            to,
            |p, sheet| p.inside(at, style, own, m, sheet),
            |p, sheet| {
                if let Some(f) = filter {
                    p.filter(f, area, style, &m, sheet);
                }
                if let Some(c) = clip {
                    p.clip(c, area, &m, sheet);
                }
                if let Some(k) = mask {
                    p.mask(k, area, &m, sheet);
                }
            },
            opacity,
            blend,
        );
    }

    /// Draws what an element shows, without its effects.
    fn inside(&mut self, at: usize, style: &Style<'a>, own: &Own<'a>, m: Matrix, to: &mut Surface) {
        let book = self.book;
        match book.name(at) {
            "g" => self.below(at, style, m, to),
            "svg" => {
                let frame = if at == 0 {
                    [0.0, 0.0, book.view.0, book.view.1]
                } else {
                    frame_of(style, at, book)
                };
                self.port(at, frame, style, own, m, to);
            }
            "switch" => {
                if let Some(child) = self.chosen(at) {
                    self.draw(child, style, m, to);
                }
            }
            "use" => {
                let Some(target) = book.target(at) else {
                    return;
                };
                let [x, y, ..] = frame_of(style, at, book);
                let m = m.then_inner(Matrix::shift(x, y));
                match book.name(target) {
                    "symbol" | "svg" => {
                        let (inner, own) = book.style(target, style);
                        if own.gone {
                            return;
                        }
                        let frame = self.used_frame(at, target, style);
                        self.deeper(|p| p.port(target, frame, &inner, &own, m, to));
                    }
                    _ => self.draw(target, style, m, to),
                }
            }
            "text" => {
                for (outline, s) in self.words(at, style) {
                    self.shape(&outline.into(), &s, own, &m, to, at);
                }
            }
            "image" => self.image(at, style, &m, to),
            _ => {
                if let Some(shape) = self.outline(at, style) {
                    self.shape(&shape, style, own, &m, to, at);
                }
            }
        }
    }

    fn below(&mut self, at: usize, style: &Style<'a>, m: Matrix, to: &mut Surface) {
        for child in &self.book.nodes[at].below {
            self.draw(*child, style, m, to);
        }
    }

    /// The one child of a `switch` that is shown: the first that asks for
    /// nothing, or for a language.
    fn chosen(&self, at: usize) -> Option<usize> {
        let below = &self.book.nodes[at].below;
        let asks = |n: usize, what: &str| self.book.nodes[n].el.attr(what).is_some();
        let fine = |n: &&usize| !asks(**n, "requiredExtensions");
        below
            .iter()
            .filter(fine)
            .find(|n| !asks(**n, "systemLanguage"))
            .or_else(|| below.iter().find(fine))
            .copied()
    }

    /// The frame of a part with its own measures where it is used.
    fn used_frame(&self, at: usize, target: usize, style: &Style<'a>) -> Area {
        let (w, h) = style.view;
        let long = |name: &str, base: f64| {
            let own = self.book.long(at, name, base, style);
            own.or_else(|| self.book.long(target, name, base, style))
                .unwrap_or(base)
                .max(0.0)
        };
        let place = |name: &str, base: f64| {
            let own = self.book.long(target, name, base, style);
            own.unwrap_or(0.0)
        };
        [
            place("x", w),
            place("y", h),
            long("width", w),
            long("height", h),
        ]
    }

    /// The matrix and the style within something with its own measures.
    fn opened(&self, at: usize, frame: Area, style: &Style<'a>) -> Option<(Matrix, Style<'a>)> {
        if frame[2] <= 0.0 || frame[3] <= 0.0 {
            return None;
        }
        let (view, m) = match self.book.view_box(at) {
            Some(v) => ((v[2], v[3]), fit(v, frame, self.book.aspect(at)).0),
            None => ((frame[2], frame[3]), Matrix::shift(frame[0], frame[1])),
        };
        let style = Style {
            view,
            ..style.clone()
        };
        Some((m, style))
    }

    fn port(
        &mut self,
        at: usize,
        frame: Area,
        style: &Style<'a>,
        own: &Own<'a>,
        m: Matrix,
        to: &mut Surface,
    ) {
        let Some((inner, style)) = self.opened(at, frame, style) else {
            return;
        };
        let inner = m.then_inner(inner);
        if own.overflow == Some(true) || at == 0 {
            self.below(at, &style, inner, to);
            return;
        }
        let [x, y, w, h] = frame;
        self.within([x, y, x + w, y + h], &m, to, |p, to| {
            p.below(at, &style, inner, to);
        });
    }

    /// The outline of a shape.
    fn outline(&self, at: usize, style: &Style) -> Option<Shape> {
        let book = self.book;
        let (w, h) = style.view;
        let long = |name: &str, base: f64| book.long(at, name, base, style);
        let or0 = |name: &str, base: f64| long(name, base).unwrap_or(0.0);
        let mut out = Shape::default();
        match book.name(at) {
            "path" => {
                let d = book.get(at, "d")?;
                // As a property of a style the outline stands in quotes.
                out = path::path(d.trim_start_matches("path(").trim_matches(['"', '\'', ')']));
            }
            "rect" => {
                let [x, y] = [or0("x", w), or0("y", h)];
                let (rw, rh) = (or0("width", w), or0("height", h));
                if rw <= 0.0 || rh <= 0.0 {
                    return None;
                }
                let (rx, ry) = (long("rx", w), long("ry", h));
                let round = |a: Option<f64>, b: Option<f64>, side: f64| {
                    a.or(b).unwrap_or(0.0).clamp(0.0, side / 2.0)
                };
                let (rx, ry) = (round(rx, ry, rw), round(ry, rx, rh));
                let (r, b) = (x + rw, y + rh);
                if rx <= 0.0 || ry <= 0.0 {
                    out.move_to((x, y));
                    out.line_to((r, y));
                    out.line_to((r, b));
                    out.line_to((x, b));
                } else {
                    let turn = |out: &mut Shape, p| out.arc_to((rx, ry), 0.0, false, true, p);
                    out.move_to((x + rx, y));
                    out.line_to((r - rx, y));
                    turn(&mut out, (r, y + ry));
                    out.line_to((r, b - ry));
                    turn(&mut out, (r - rx, b));
                    out.line_to((x + rx, b));
                    turn(&mut out, (x, b - ry));
                    out.line_to((x, y + ry));
                    turn(&mut out, (x + rx, y));
                }
                out.close();
            }
            "circle" | "ellipse" => {
                let (cx, cy) = (or0("cx", w), or0("cy", h));
                let (rx, ry) = if book.name(at) == "circle" {
                    let r = or0("r", style.slope());
                    (r, r)
                } else {
                    let (a, b) = (long("rx", w), long("ry", h));
                    (a.or(b).unwrap_or(0.0), b.or(a).unwrap_or(0.0))
                };
                if rx <= 0.0 || ry <= 0.0 {
                    return None;
                }
                out.move_to((cx + rx, cy));
                for p in [(cx, cy + ry), (cx - rx, cy), (cx, cy - ry), (cx + rx, cy)] {
                    out.arc_to((rx, ry), 0.0, false, true, p);
                }
                out.close();
            }
            "line" => {
                out.move_to((or0("x1", w), or0("y1", h)));
                out.line_to((or0("x2", w), or0("y2", h)));
            }
            name @ ("polyline" | "polygon") => {
                let points = path::numbers(book.get(at, "points")?);
                for (i, p) in points.as_chunks::<2>().0.iter().enumerate() {
                    let p = (p[0], p[1]);
                    if i == 0 {
                        out.move_to(p);
                    } else {
                        out.line_to(p);
                    }
                }
                if name == "polygon" {
                    out.close();
                }
            }
            _ => return None,
        }
        (!out.outline.0.is_empty()).then_some(out)
    }

    /// The box around what an element covers when it is filled; `m` leads
    /// to the measures the box is wanted in. `style` is its own.
    fn area(&mut self, at: usize, style: &Style<'a>, m: Matrix) -> Option<Area> {
        if self.late() {
            return None;
        }
        self.deeper(|p| p.area_of(at, style, m)).flatten()
    }

    fn area_of(&mut self, at: usize, style: &Style<'a>, m: Matrix) -> Option<Area> {
        let book = self.book;
        let one = |p: &mut Self, n: usize, outer: &Style<'a>, m: Matrix| {
            if matches!(
                book.name(n),
                "defs" | "symbol" | "clipPath" | "mask" | "marker" | "pattern"
            ) {
                return None;
            }
            let (s, own) = book.style(n, outer);
            if own.gone {
                return None;
            }
            p.area(n, &s, m.then_inner(own.m))
        };
        let all = |p: &mut Self, n: usize, outer: &Style<'a>, m: Matrix| {
            let below = book.nodes[n].below.iter();
            below.fold(None, |sum, c| join(sum, one(p, *c, outer, m)))
        };
        match book.name(at) {
            "g" => all(self, at, style, m),
            "svg" => {
                let frame = if at == 0 {
                    [0.0, 0.0, book.view.0, book.view.1]
                } else {
                    frame_of(style, at, book)
                };
                let (inner, style) = self.opened(at, frame, style)?;
                all(self, at, &style, m.then_inner(inner))
            }
            "switch" => {
                let child = self.chosen(at)?;
                one(self, child, style, m)
            }
            "use" => {
                let target = book.target(at)?;
                let [x, y, ..] = frame_of(style, at, book);
                let m = m.then_inner(Matrix::shift(x, y));
                if !matches!(book.name(target), "symbol" | "svg") {
                    return one(self, target, style, m);
                }
                let frame = self.used_frame(at, target, style);
                let (inner, own) = book.style(target, style);
                if own.gone {
                    return None;
                }
                let (n, style) = self.opened(target, frame, &inner)?;
                all(self, target, &style, m.then_inner(n))
            }
            "text" => {
                let words = self.words(at, style);
                let boxes = words.iter().map(|(o, _)| bounds(&o.moved(&m)));
                boxes.fold(None, join)
            }
            "image" => {
                let [x, y, w, h] = self.image_frame(at, style)?;
                bounds(&Outline::rect(x, y, w, h).moved(&m))
            }
            _ => bounds(&self.outline(at, style)?.outline.moved(&m)),
        }
    }

    /// Fills an outline, draws its line and its markers.
    fn shape(
        &mut self,
        shape: &Shape,
        style: &Style<'a>,
        own: &Own<'a>,
        m: &Matrix,
        to: &mut Surface,
        at: usize,
    ) {
        let name = self.book.name(at);
        let letters = name == "text";
        if style.hidden {
            return;
        }
        // Letters may lie over themselves.
        let rule = |even_odd: bool| {
            if even_odd && !letters {
                Rule::EvenOdd
            } else {
                Rule::NonZero
            }
        };
        if self.cutting {
            let rule = rule(style.clip_even_odd);
            if let Some(c) = self.canvas.cover_by(&shape.outline, m, None, rule) {
                to.paint(&c, &Ink::Solid([255; 4]), 1.0);
            }
            return;
        }
        let order = if style.stroke_first {
            [false, true]
        } else {
            [true, false]
        };
        for fill in order {
            let (spec, opacity) = if fill {
                (style.fill, style.fill_opacity)
            } else {
                (style.stroke, style.stroke_opacity)
            };
            if spec == Spec::None || opacity <= 0.0 || (!fill && style.width <= 0.0) {
                continue;
            }
            let cover = if fill {
                let rule = rule(style.even_odd);
                self.canvas.cover_by(&shape.outline, m, None, rule)
            } else {
                self.stroke(&shape.outline, (style, own), m, at)
            };
            let Some(cover) = cover else { continue };
            if let Some(ink) = self.ink(spec, style, &shape.outline, m) {
                to.paint(&cover, &ink, opacity);
            }
        }
        // Only lines have them.
        let line = matches!(name, "path" | "line" | "polyline" | "polygon");
        if line && style.markers.iter().any(Option::is_some) {
            self.markers(shape, style, m, to);
        }
    }

    /// What the line of an outline covers.
    fn stroke(
        &mut self,
        outline: &Outline,
        (style, own): (&Style, &Own),
        m: &Matrix,
        at: usize,
    ) -> Option<Cover> {
        let by = if own.still { self.unit / m.size() } else { 1.0 };
        // Dashes may be given in a measure of their own.
        let said = self
            .book
            .get(at, "pathLength")
            .filter(|_| !style.dash.is_empty());
        let said = said.and_then(|v| path::Numbers::new(v).number());
        let unit = match said.filter(|v| *v > 0.0) {
            Some(said) => outline.length(m.size()) / said,
            None => by,
        };
        let pen = Pen {
            width: style.width * by,
            dash: style.dash.iter().map(|d| d * unit).collect(),
            cap: style.cap,
            join: style.join,
            miter: style.miter,
            start: style.dash_at * unit,
            bands: Vec::new(),
        };
        let [a, b, c, d, ..] = m.0;
        let even = (a * c + b * d).abs() < 1.0e-6 * m.size().powi(2)
            && (a.hypot(b) / c.hypot(d) - 1.0).abs() < 1.0e-6;
        if even || own.still {
            return self.canvas.cover(outline, m, Some(&pen));
        }
        // The line is distorted with the picture: it is drawn in a size
        // close to the last one, and its outline is moved to its place.
        let s = a.hypot(b).max(c.hypot(d));
        let large = outline.moved(&Matrix::scale(s, s));
        let fits = bounds(&large).is_some_and(|b| b.iter().all(|v| v.abs() < MAX_PLAIN));
        if !fits {
            self.note("the width of a very long line that is distorted");
            return self.canvas.cover(outline, m, Some(&pen));
        }
        let far = [-MAX_PLAIN, -MAX_PLAIN, MAX_PLAIN, MAX_PLAIN];
        let large = large.dashes(&pen, s, &far).unwrap_or(large);
        let line = large.line_of(&pen, s)?;
        let back = m.then_inner(Matrix::scale(1.0 / s, 1.0 / s));
        let cover = self.canvas.cover_by(&line, &back, None, Rule::NonZero)?;
        if pen.join != Join::Miter {
            return Some(cover);
        }
        let tips = large.tips(pen.width * s, pen.miter);
        let tips = self.canvas.cover_by(&tips, &back, None, Rule::NonZero);
        Cover::joined(&std::iter::once(cover).chain(tips).collect::<Vec<_>>())
    }

    fn markers(&mut self, shape: &Shape, style: &Style<'a>, m: &Matrix, to: &mut Surface) {
        let book = self.book;
        let find = |id: Option<&str>| id.and_then(|id| book.find(id, "marker"));
        let [start, mid, end] = style.markers.map(find);
        let last = shape.corners.len().saturating_sub(1);
        for (i, corner) in shape.corners.iter().enumerate() {
            if self.late() {
                return;
            }
            // A line of one point has a beginning and an end.
            let here = [
                start.filter(|_| i == 0).map(|n| (n, true)),
                mid.filter(|_| i > 0 && i < last).map(|n| (n, false)),
                end.filter(|_| i == last).map(|n| (n, false)),
            ];
            for (at, first) in here.into_iter().flatten() {
                let natural = book.natural(at);
                let (_, own) = book.style(at, &natural);
                let long = |name: &str, base: f64, usual: f64| {
                    book.long(at, name, base, &natural).unwrap_or(usual)
                };
                let (w, h) = natural.view;
                let frame = [
                    0.0,
                    0.0,
                    long("markerWidth", w, 3.0),
                    long("markerHeight", h, 3.0),
                ];
                let Some((inner, below)) = self.opened(at, frame, &natural) else {
                    continue;
                };
                let turn = match book.get(at, "orient").unwrap_or("0") {
                    "auto" => corner.angle(),
                    "auto-start-reverse" if first => corner.angle() + 180.0,
                    "auto-start-reverse" => corner.angle(),
                    fixed => path::numbers(fixed).first().copied().unwrap_or(0.0),
                };
                let by = if book.get(at, "markerUnits") == Some("userSpaceOnUse") {
                    1.0
                } else {
                    style.width
                };
                let (rx, ry) = inner.apply(long("refX", w, 0.0), long("refY", h, 0.0));
                let place = m
                    .then_inner(Matrix::shift(corner.at.0, corner.at.1))
                    .then_inner(Matrix::turn(turn, 0.0, 0.0))
                    .then_inner(Matrix::scale(by, by))
                    .then_inner(Matrix::shift(-rx, -ry));
                let inner = place.then_inner(inner);
                // A marker may take the colours of its line.
                let below = Style {
                    line: [style.fill, style.stroke].map(|s| match s {
                        Spec::Current => Spec::Color(style.color),
                        s => s,
                    }),
                    ..below
                };
                self.deeper(|p| {
                    if own.overflow == Some(true) {
                        p.below(at, &below, inner, to);
                    } else {
                        p.within(frame, &place, to, |p, to| p.below(at, &below, inner, to));
                    }
                });
            }
        }
    }

    /// What something is painted with.
    fn ink(
        &mut self,
        spec: Spec<'a>,
        style: &Style<'a>,
        outline: &Outline,
        m: &Matrix,
    ) -> Option<Ink> {
        let book = self.book;
        let (id, other) = match spec {
            Spec::None => return None,
            Spec::Color(c) => return Some(Ink::Solid(rgba(c))),
            Spec::Current => return Some(Ink::Solid(rgba(style.color))),
            Spec::Part(id, other) => {
                let other = match other {
                    Other::None => None,
                    Other::Current => Some(style.color),
                    Other::Color(c) => Some(c),
                };
                (id, other.map(|c| Ink::Solid(rgba(c))))
            }
        };
        let Some(at) = book.ids.get(id).copied() else {
            return other;
        };
        let chain = book.chain(at);
        match book.name(at) {
            "linearGradient" | "radialGradient" => {
                let area = bounds(outline)?;
                self.gradient(at, &chain, style, area, m).or(other)
            }
            "pattern" => {
                let area = bounds(outline)?;
                self.pattern(&chain, style, area, m)
            }
            _ => other,
        }
    }

    /// A gradient, unless it has no measure.
    fn gradient(
        &mut self,
        at: usize,
        chain: &[usize],
        style: &Style<'a>,
        area: Area,
        m: &Matrix,
    ) -> Option<Ink> {
        let book = self.book;
        let shares = book.said(chain, "gradientUnits") != Some("userSpaceOnUse");
        let long = |name: &str, base: f64, usual: f64| match book.said(chain, name) {
            Some(v) if shares => length(v, 1.0, 1.0).unwrap_or(usual),
            Some(v) => length(v, base, style.size).unwrap_or(usual),
            None if shares => usual,
            None => usual * base,
        };
        let mut lead = *m;
        if shares {
            if area[2] <= area[0] || area[3] <= area[1] {
                return None;
            }
            lead = lead.then_inner(shares_of(area));
        }
        if let Some(t) = book
            .said(chain, "gradientTransform")
            .or_else(|| book.said(chain, "transform"))
        {
            lead = lead.then_inner(path::matrix(t).unwrap_or(Matrix::ONE));
        }
        let back = lead.inverse()?;
        let mut stops: Vec<(f64, [u8; 4])> = Vec::new();
        let with = chain.iter().find(|n| {
            let below = &book.nodes[**n].below;
            below.iter().any(|c| book.name(*c) == "stop")
        });
        if let Some(n) = with {
            let outer = book.natural(*n);
            for stop in book.nodes[*n].below.iter().take(1000) {
                if book.name(*stop) != "stop" {
                    continue;
                }
                let own = book.style(*stop, &outer).1;
                let at = book.get(*stop, "offset").and_then(share).unwrap_or(0.0);
                // A stop never lies before the one before it.
                let at = stops.last().map_or(at, |s| at.max(s.0));
                stops.push((at, rgba(own.stop)));
            }
        }
        let last = stops.last()?.1;
        if stops.len() == 1 {
            return Some(Ink::Solid(last));
        }
        let spread = match book.said(chain, "spreadMethod") {
            Some("reflect") => Spread::Reflect,
            Some("repeat") => Spread::Repeat,
            _ => Spread::Pad,
        };
        let (w, h) = style.view;
        let ink = if book.name(at) == "linearGradient" {
            let from = (long("x1", w, 0.0), long("y1", h, 0.0));
            let to = (long("x2", w, 1.0), long("y2", h, 0.0));
            if from == to {
                return Some(Ink::Solid(last));
            }
            Ink::Linear {
                ramp: surface::ramp(&stops),
                spread,
                from,
                to,
                back,
            }
        } else {
            let center = (long("cx", w, 0.5), long("cy", h, 0.5));
            let r = long("r", style.slope(), 0.5);
            let fr = long("fr", style.slope(), 0.0).max(0.0);
            let or = |name: &str, base: f64, usual: f64| match book.said(chain, name) {
                Some(_) => long(name, base, 0.5),
                None => usual,
            };
            let focus = (or("fx", w, center.0), or("fy", h, center.1));
            if r <= 0.0 {
                return Some(Ink::Solid(last));
            }
            Ink::Radial {
                ramp: surface::ramp(&stops),
                spread,
                center,
                r,
                focus,
                fr,
                back,
            }
        };
        Some(ink)
    }

    /// A pattern, drawn once as a tile.
    fn pattern(
        &mut self,
        chain: &[usize],
        style: &Style<'a>,
        area: Area,
        m: &Matrix,
    ) -> Option<Ink> {
        let book = self.book;
        let shares = book.said(chain, "patternUnits") != Some("userSpaceOnUse");
        let (w, h) = if shares { (1.0, 1.0) } else { style.view };
        let long = |name: &str, base: f64| {
            let size = if shares { 1.0 } else { style.size };
            book.said(chain, name)
                .and_then(|v| length(v, base, size))
                .unwrap_or(0.0)
        };
        let mut tile = [
            long("x", w),
            long("y", h),
            long("width", w),
            long("height", h),
        ];
        let (aw, ah) = (area[2] - area[0], area[3] - area[1]);
        if shares {
            tile = [
                area[0] + tile[0] * aw,
                area[1] + tile[1] * ah,
                tile[2] * aw,
                tile[3] * ah,
            ];
        }
        if !(tile[2] > 0.0 && tile[3] > 0.0) {
            return None;
        }
        let mut lead = *m;
        if let Some(t) = book
            .said(chain, "patternTransform")
            .or_else(|| book.said(chain, "transform"))
        {
            lead = lead.then_inner(path::matrix(t).unwrap_or(Matrix::ONE));
        }
        let [a, b, c, d, ..] = lead.0;
        let side = |v: f64| (v - 1.0e-6).ceil().clamp(1.0, MAX_TILE);
        let (tw, th) = (side(tile[2] * a.hypot(b)), side(tile[3] * c.hypot(d)));
        // From the measures of the pattern to the pixels of the tile.
        let onto =
            Matrix::scale(tw / tile[2], th / tile[3]).then_inner(Matrix::shift(-tile[0], -tile[1]));
        let back = onto.then_inner(lead.inverse()?);
        let with = *chain.iter().find(|n| !book.nodes[**n].below.is_empty())?;
        let view = chain.iter().find_map(|n| Some((*n, book.view_box(*n)?)));
        // The content counts from the corner of the tile.
        let inner = match view {
            Some((n, v)) => fit(v, tile, book.aspect(n)).0,
            None => {
                let start = Matrix::shift(tile[0], tile[1]);
                if book.said(chain, "patternContentUnits") == Some("objectBoundingBox") {
                    start.then_inner(Matrix::scale(aw, ah))
                } else {
                    start
                }
            }
        };
        let lead = onto.then_inner(inner);
        let mut key = [0u64; 10];
        for (k, v) in key.iter_mut().zip(lead.0.iter().chain(&[tw, th])) {
            *k = v.to_bits();
        }
        let known = self.tiles.iter().find(|t| t.0 == with && t.1 == key);
        if let Some((.., tile)) = known {
            let tile = Rc::clone(tile);
            return Some(Ink::Tile { tile, back });
        }
        let dots = tw as usize * th as usize;
        while !self.room.has(dots) && !self.tiles.is_empty() {
            self.tiles.remove(0);
        }
        if !self.room.has(dots) {
            self.note("patterns within too many other patterns");
            return None;
        }
        let mut sheet = self.room.sheet(tw as usize, th as usize);
        let mut painter = Painter {
            book,
            canvas: Canvas::measures(tw as usize, th as usize, self.canvas.deadline),
            spare: Vec::new(),
            notes: &mut *self.notes,
            tiles: Vec::new(),
            pictures: &mut *self.pictures,
            inner: &mut *self.inner,
            depth: self.depth,
            sheets: self.sheets,
            room: self.room,
            cutting: false,
            unit: self.unit,
        };
        let natural = book.natural(with);
        painter.deeper(|p| p.below(with, &natural, lead, &mut sheet));
        let tile = Rc::new(sheet);
        if self.tiles.len() >= 8 {
            self.tiles.remove(0);
        }
        self.tiles.push((with, key, Rc::clone(&tile)));
        Some(Ink::Tile { tile, back })
    }

    /// Keeps what lies within a cut.
    fn clip(&mut self, at: usize, area: Option<Area>, m: &Matrix, sheet: &mut Surface) {
        let book = self.book;
        let natural = book.natural(at);
        let own = book.style(at, &natural).1;
        let mut lead = m.then_inner(own.m);
        if book.get(at, "clipPathUnits") == Some("objectBoundingBox") {
            let Some(area) = area else {
                sheet.clear();
                return;
            };
            lead = lead.then_inner(shares_of(area));
        }
        if !self.has_room() {
            return;
        }
        let mut shape = self.sheet();
        let before = std::mem::replace(&mut self.cutting, true);
        self.deeper(|p| {
            // Only shapes and letters cut, and one of them used from
            // elsewhere; a group shows nothing here.
            let shows = |n: usize| {
                matches!(
                    book.name(n),
                    "path"
                        | "rect"
                        | "circle"
                        | "ellipse"
                        | "line"
                        | "polyline"
                        | "polygon"
                        | "text"
                )
            };
            for child in &book.nodes[at].below {
                let used = (book.name(*child) == "use").then(|| book.target(*child));
                if shows(*child) || used.flatten().is_some_and(shows) {
                    p.draw(*child, &natural, lead, &mut shape);
                }
            }
            // A cut may be cut itself.
            if let Some(next) = own.clip.and_then(|id| book.find(id, "clipPath")) {
                p.clip(next, area, m, &mut shape);
            }
        });
        self.cutting = before;
        sheet.outside(shape.used);
        sheet.keep(|i| shape.data[i][3]);
        self.give_back(shape);
    }

    /// The part of the sheet that a filter or a mask is about.
    fn region(&self, at: usize, units: &str, area: Option<Area>, style: &Style) -> Option<Area> {
        let book = self.book;
        let shares = book.get(at, units) != Some("userSpaceOnUse");
        let (w, h) = if shares { (1.0, 1.0) } else { style.view };
        let long = |name: &str, base: f64, usual: f64| {
            let size = if shares { 1.0 } else { style.size };
            let said = book.get(at, name).and_then(|v| length(v, base, size));
            said.unwrap_or(usual * base)
        };
        let (x, y) = (long("x", w, -0.1), long("y", h, -0.1));
        let (w, h) = (long("width", w, 1.2), long("height", h, 1.2));
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        if !shares {
            return Some([x, y, x + w, y + h]);
        }
        let a = area?;
        let m = shares_of(a);
        let ((l, t), (r, b)) = (m.apply(x, y), m.apply(x + w, y + h));
        Some([l, t, r, b])
    }

    /// Keeps as much of the sheet as a mask is bright.
    fn mask(&mut self, at: usize, area: Option<Area>, m: &Matrix, sheet: &mut Surface) {
        let book = self.book;
        let natural = book.natural(at);
        let own = book.style(at, &natural).1;
        let Some(region) = self.region(at, "maskUnits", area, &natural) else {
            sheet.clear();
            return;
        };
        let mut lead = *m;
        if book.get(at, "maskContentUnits") == Some("objectBoundingBox") {
            let Some(area) = area else {
                sheet.clear();
                return;
            };
            lead = lead.then_inner(shares_of(area));
        }
        if !self.has_room() {
            return;
        }
        let mut shape = self.sheet();
        self.deeper(|p| p.below(at, &natural, lead, &mut shape));
        let cover = self.canvas.cover(&around(region), m, None);
        shape.keep_cover(cover.as_ref());
        if let Some(next) = own.mask.and_then(|id| book.find(id, "mask")) {
            self.deeper(|p| p.mask(next, area, m, &mut shape));
        }
        sheet.outside(shape.used);
        sheet.keep(|i| {
            let [r, g, b, a] = shape.data[i].map(u32::from);
            if own.by_alpha {
                a as u8
            } else {
                ((r * 2126 + g * 7152 + b * 722 + 5000) / 10_000) as u8
            }
        });
        self.give_back(shape);
    }

    /// The picture an `image` shows.
    fn pixels(&mut self, at: usize) -> Option<Rc<Pixels>> {
        if let Some(known) = self.pictures.get(&at) {
            return known.clone();
        }
        let read = || {
            let (_, body) = self.book.href(at)?.split_once(',')?;
            let data = image::base64(body)?;
            let info = image::sniff(&data, crate::pixels::MAX_PIXELS as u32, &Limits::default());
            let info = info.ok().filter(|i| i.format != image::Format::Svg)?;
            Some((data, info))
        };
        let found = read();
        let dots = found
            .as_ref()
            .map_or(0, |(_, i)| u64::from(i.width) * u64::from(i.height));
        let out = if dots > *self.inner || self.late() {
            None
        } else {
            *self.inner -= dots;
            // Browsers turn a photo that is stored on its side.
            found.and_then(|(data, info)| {
                let how = image::orientation(&data).unwrap_or(1);
                let read = Pixels::read(&data, &info).ok()?;
                Some(Rc::new(read.turned(how)))
            })
        };
        if out.is_none() {
            self.note("a picture inside of it");
        }
        self.pictures.insert(at, out.clone());
        out
    }

    /// Where an image stands; its own size counts where none is given.
    fn image_frame(&mut self, at: usize, style: &Style<'a>) -> Option<Area> {
        let book = self.book;
        let (w, h) = style.view;
        let given = (
            book.long(at, "width", w, style),
            book.long(at, "height", h, style),
        );
        let x = book.long(at, "x", w, style).unwrap_or(0.0);
        let y = book.long(at, "y", h, style).unwrap_or(0.0);
        let (w, h) = if let (Some(w), Some(h)) = given {
            (w, h)
        } else {
            let p = self.pixels(at)?;
            let (pw, ph) = (p.width as f64, p.height as f64);
            match given {
                (Some(w), None) => (w, w * ph / pw),
                (None, Some(h)) => (h * pw / ph, h),
                _ => (pw, ph),
            }
        };
        (w > 0.0 && h > 0.0).then_some([x, y, w, h])
    }

    fn image(&mut self, at: usize, style: &Style<'a>, m: &Matrix, to: &mut Surface) {
        if style.hidden {
            return;
        }
        let Some(frame) = self.image_frame(at, style) else {
            return;
        };
        if let Some(pixels) = self.pixels(at) {
            self.lay(at, pixels, frame, m, to);
        }
    }

    /// Lays the pixels of an element into a frame.
    fn lay(
        &mut self,
        at: usize,
        mut pixels: Rc<Pixels>,
        frame: Area,
        m: &Matrix,
        to: &mut Surface,
    ) {
        let own = [0.0, 0.0, pixels.width as f64, pixels.height as f64];
        let (inner, sticks_out) = fit(own, frame, self.book.aspect(at));
        let mut lead = m.then_inner(inner);
        while lead.size() < 0.5 && pixels.width > 1 && pixels.height > 1 {
            let half = pixels.half();
            lead = lead.then_inner(Matrix::scale(
                pixels.width as f64 / half.width as f64,
                pixels.height as f64 / half.height as f64,
            ));
            pixels = half;
        }
        let Some(back) = lead.inverse() else { return };
        let whole = Outline::rect(0.0, 0.0, pixels.width as f64, pixels.height as f64);
        let cover = if sticks_out {
            let [x, y, w, h] = frame;
            self.canvas.cover(&Outline::rect(x, y, w, h), m, None)
        } else {
            self.canvas.cover(&whole, &lead, None)
        };
        if let Some(c) = cover {
            let ink = if self.cutting {
                Ink::Solid([255; 4])
            } else {
                Ink::Picture { pixels, back }
            };
            to.paint(&c, &ink, 1.0);
        }
    }
}

/// What PowerPoint leaves out of an SVG or shows otherwise, as was seen in
/// PowerPoint for Mac. The text of some and whole shapes vanish there without
/// a word, so it is better known before.
pub fn lacks(
    data: &[u8],
    limits: &Limits,
    deadline: Option<Instant>,
) -> Result<Vec<&'static str>, String> {
    let root = xml::parse(data, limits).map_err(|e| e.to_string())?;
    let sheet = sheet_of(&root);
    let book = Book::new(&root, &sheet, (1.0, 1.0));
    let mut out: Vec<&'static str> = Vec::new();
    for at in 0..book.nodes.len() {
        if at % 256 == 0 && deadline.is_some_and(|d| Instant::now() >= d) {
            break;
        }
        let mut see = |what| {
            if !out.contains(&what) {
                out.push(what);
            }
        };
        let name = book.name(at);
        let said =
            |key: &str, usual: &[&str]| book.get(at, key).is_some_and(|v| !usual.contains(&v));
        match name {
            "textPath" => see("text along a line, which vanishes"),
            "feDropShadow" => {
                see("what has a shadow by \"feDropShadow\", which vanishes with it");
            }
            "text" | "tspan" => {
                if said("rotate", &["0"]) {
                    see("turned letters, which stand upright");
                }
                if said("dominant-baseline", &["auto", "alphabetic", "baseline"]) {
                    see("the height of text with a \"dominant-baseline\"");
                }
            }
            "radialGradient"
                if ["fx", "fy"].into_iter().zip(["cx", "cy"]).any(|(f, c)| {
                    said(f, &["50%", "0.5", ".5"]) && book.get(at, f) != book.get(at, c)
                }) =>
            {
                see("the focus of a gradient, which is in the middle");
            }
            _ => {}
        }
        if book.get(at, "font").is_some() && name != "style" {
            see(
                "letters that are described by \"font\" in one; use \"font-size\", \"font-weight\" and \"font-family\"",
            );
        }
        if said("mix-blend-mode", &["normal"]) {
            see("colours that are mixed by \"mix-blend-mode\"");
        }
        if said("vector-effect", &["none"]) {
            see("lines that keep their width");
        }
    }
    Ok(out)
}

fn sheet_of(root: &Element) -> Sheet {
    let mut sheet = Sheet::default();
    root.walk(&mut |e| {
        if e.is(SVG_NS, "style") {
            sheet.add(&e.text());
        }
    });
    sheet.sort();
    sheet
}

/// An SVG as pixels.
pub struct Drawn {
    pub pixels: Pixels,
    /// What is not drawn as it should be.
    pub notes: Vec<&'static str>,
}

/// Draws an SVG, checked before, so that its longer side has so many pixels.
pub fn draw(
    data: &[u8],
    side: usize,
    max_side: u32,
    limits: &Limits,
    deadline: Option<Instant>,
) -> Result<Drawn, String> {
    let size = kheru_ooxml::svg::check(data, max_side, limits).map_err(|e| e.to_string())?;
    let root = xml::parse(data, limits).map_err(|e| e.to_string())?;
    let by = side as f64 / size.0.max(size.1);
    let pixels = |v: f64| ((v * by).round() as usize).clamp(1, side.max(1));
    let (width, height) = (pixels(size.0), pixels(size.1));
    let sheet = sheet_of(&root);
    let mut notes = Vec::new();
    if sheet.strange {
        notes.push("rules of a style sheet that are not understood");
    }
    let book = Book::new(&root, &sheet, size);
    let room = Room::new(MAX_DOTS);
    let mut surface = Surface::new(width, height);
    let mut painter = Painter {
        book: &book,
        canvas: Canvas::measures(width, height, deadline),
        spare: Vec::new(),
        notes: &mut notes,
        tiles: Vec::new(),
        pictures: &mut HashMap::new(),
        inner: &mut { MAX_INNER },
        depth: 0,
        sheets: 1,
        room: &room,
        cutting: false,
        unit: by,
    };
    let m = Matrix::scale(width as f64 / size.0, height as f64 / size.1);
    painter.draw(0, &Style::new(size), m, &mut surface);
    if book.room.get() == 0 {
        painter.note("rules of a style sheet for very many elements");
    }
    // The time may have ended within the last outline.
    painter.late();
    if painter.canvas.dropped() {
        painter.note("an outline with too many corners");
    }
    Ok(Drawn {
        pixels: Pixels::from_dots(width, height, surface.data, (size.0 * 0.75, size.1 * 0.75)),
        notes,
    })
}

#[cfg(test)]
mod tests;
