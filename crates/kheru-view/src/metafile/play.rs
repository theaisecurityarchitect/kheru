//! The state Windows keeps while it draws, and the drawing itself. EMF and
//! WMF differ in how calls are written down, not in what they do.

use std::borrow::Cow;
use std::rc::Rc;
use std::time::Instant;

use super::dib::{Bitmap, Content};
use super::{Ink, Point, Rgb, Sheet, Stroke, Trace, Words};
use crate::canvas::Matrix;

/// The most states that are put aside.
const MAX_SAVED: usize = 256;
/// The most that is remembered of an outline, in bytes.
const MAX_TRACE: usize = 16 << 20;

/// Colour as a number: red is the lowest byte.
pub fn rgb(v: u32) -> Rgb {
    [v as u8, (v >> 8) as u8, (v >> 16) as u8]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    /// Kind of line, ends and corners, as Windows numbers them.
    pub style: u32,
    pub width: f64,
    pub color: Rgb,
    /// Dashes of its own.
    pub dash: Vec<f64>,
    /// Whether the line is drawn with a width of its own.
    pub wide: bool,
}

#[derive(Debug, Clone)]
pub enum Brush {
    None,
    Plain(Rgb),
    Hatch(u32, Rgb),
    /// A bitmap; the colours of one with two are those of text and ground.
    Tile(Rc<Bitmap>, bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub height: f64,
    /// Tenths of a degree against the clock.
    pub turn: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub charset: u8,
    pub family: String,
}

#[derive(Debug, Clone)]
pub enum Object {
    Pen(Pen),
    Brush(Brush),
    Font(Font),
    /// Rectangles.
    Region(Rc<Vec<[f64; 4]>>),
    Other,
}

/// What drawing is kept to.
#[derive(Debug, Clone)]
struct Clip {
    id: usize,
    /// The outline alone, if it is not within another one.
    trace: Option<Rc<Trace>>,
    /// Whether the outline is that of one call, so that no figure of it is
    /// taken to lie upon another one.
    single: bool,
}

/// What is put aside while a part is put together.
pub struct Held {
    outer: Option<Clip>,
    before: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct State {
    pub window: (Point, Point),
    pub view: (Point, Point),
    pub mode: u32,
    pub world: Matrix,
    pub pen: Pen,
    pub brush: Brush,
    pub font: Font,
    pub text_color: Rgb,
    pub ground: Rgb,
    pub opaque: bool,
    pub even: bool,
    pub align: u32,
    pub rop: u32,
    pub at: Point,
    pub clockwise: bool,
    pub miter: f64,
    /// Added to the width of every character.
    pub extra: f64,
    clip: Option<Clip>,
}

pub struct Player {
    pub sheet: Sheet,
    pub state: State,
    saved: Vec<State>,
    objects: Vec<Option<Object>>,
    /// No place before this one is free.
    free: usize,
    /// What all that drawing is kept to lies within, while a part is put
    /// together.
    within: Option<usize>,
    /// The outline that is being collected.
    pub path: Option<Trace>,
    /// The one that was collected last.
    pub ready: Trace,
    /// Dots of the sheet for a millimetre.
    pub per_mm: Point,
    /// How wide the thinnest line is.
    pub hair: f64,
}

/// A part of a bitmap and where it goes to.
pub struct Blit {
    pub to: [f64; 4],
    /// Left, top, width and height in pixels; all of it if not given.
    pub from: Option<[f64; 4]>,
    pub rop: u32,
}

/// The outline of an ellipse or a part of it, from one angle on for another.
pub fn arc(
    m: &Matrix,
    (cx, cy): Point,
    (rx, ry): Point,
    from: f64,
    sweep: f64,
    out: &mut Vec<Point>,
) {
    let parts = (sweep.abs() / 90.0).ceil().clamp(1.0, 4.0);
    let step = (sweep / parts).to_radians();
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut a = from.to_radians();
    let at = |x: f64, y: f64| m.apply(cx + x * rx, cy + y * ry);
    out.push(at(a.cos(), a.sin()));
    for _ in 0..parts as usize {
        let b = a + step;
        let ((s, c), (t, d)) = (a.sin_cos(), b.sin_cos());
        out.push(at(c - k * s, s + k * c));
        out.push(at(d + k * t, t - k * d));
        out.push(at(d, t));
        a = b;
    }
}

impl Player {
    pub fn new(hair: f64, per_mm: Point, end: Option<Instant>) -> Self {
        Self {
            sheet: Sheet::new(end),
            state: State {
                window: ((0.0, 0.0), (1.0, 1.0)),
                view: ((0.0, 0.0), (1.0, 1.0)),
                mode: 1,
                world: Matrix::ONE,
                pen: stock(7).and_then(|o| o.pen()).expect("a pen"),
                brush: Brush::Plain([255; 3]),
                font: Font {
                    height: 0.0,
                    turn: 0.0,
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    charset: 0,
                    family: "Arial".into(),
                },
                text_color: [0; 3],
                ground: [255; 3],
                opaque: true,
                even: true,
                align: 0,
                rop: 13,
                at: (0.0, 0.0),
                clockwise: false,
                miter: 10.0,
                extra: 0.0,
                clip: None,
            },
            saved: Vec::new(),
            objects: Vec::new(),
            free: 0,
            within: None,
            path: None,
            ready: Trace::default(),
            per_mm,
            hair,
        }
    }

    pub fn save(&mut self) {
        if self.saved.len() < MAX_SAVED {
            self.saved.push(self.state.clone());
        }
    }

    /// Below zero counts from the last one, above from the first.
    pub fn restore(&mut self, which: i32) {
        let at = if which < 0 {
            self.saved.len().checked_sub(which.unsigned_abs() as usize)
        } else {
            (which as usize).checked_sub(1)
        };
        if let Some(at) = at.filter(|a| *a < self.saved.len()) {
            self.saved.truncate(at + 1);
            if let Some(s) = self.saved.pop() {
                self.state = s;
            }
        }
    }

    /// Keeps an object in the place of this number.
    pub fn keep(&mut self, at: usize, object: Object) {
        if at >= 65_536 {
            return;
        }
        if self.objects.len() <= at {
            self.objects.resize(at + 1, None);
        }
        self.objects[at] = Some(object);
    }

    /// Keeps an object in the first free place.
    pub fn add(&mut self, object: Object) {
        while matches!(self.objects.get(self.free), Some(Some(_))) {
            self.free += 1;
        }
        self.keep(self.free, object);
    }

    pub fn object(&self, at: usize) -> Option<&Object> {
        self.objects.get(at)?.as_ref()
    }

    pub fn delete(&mut self, at: usize) {
        if let Some(o) = self.objects.get_mut(at) {
            *o = None;
            self.free = self.free.min(at);
        }
    }

    pub fn select(&mut self, object: Option<Object>) {
        match object {
            Some(Object::Pen(p)) => self.state.pen = p,
            Some(Object::Brush(b)) => self.state.brush = b,
            Some(Object::Font(f)) => self.state.font = f,
            _ => {}
        }
    }

    /// From a page to the sheet.
    fn page(&self) -> Matrix {
        let s = &self.state;
        let mm = |v: f64| {
            Matrix([
                self.per_mm.0 * v,
                0.0,
                0.0,
                -self.per_mm.1 * v,
                s.view.0.0,
                s.view.0.1,
            ])
        };
        let scale = match s.mode {
            2 => mm(0.1),
            3 => mm(0.01),
            4 => mm(0.254),
            5 => mm(0.0254),
            6 => mm(25.4 / 1440.0),
            7 | 8 => {
                let by = |v: f64, w: f64| if w == 0.0 { 1.0 } else { v / w };
                let (mut x, mut y) = (by(s.view.1.0, s.window.1.0), by(s.view.1.1, s.window.1.1));
                if s.mode == 7 {
                    let least = x.abs().min(y.abs());
                    (x, y) = (least.copysign(x), least.copysign(y));
                }
                Matrix([x, 0.0, 0.0, y, s.view.0.0, s.view.0.1])
            }
            _ => Matrix([1.0, 0.0, 0.0, 1.0, s.view.0.0, s.view.0.1]),
        };
        scale.then_inner(Matrix::shift(-s.window.0.0, -s.window.0.1))
    }

    /// From the numbers of the calls to the sheet.
    pub fn matrix(&self) -> Matrix {
        self.page().then_inner(self.state.world)
    }

    pub fn point(&self, p: Point) -> Point {
        self.matrix().apply(p.0, p.1)
    }

    fn stroke(&self) -> Option<Stroke> {
        let pen = &self.state.pen;
        let kind = pen.style & 15;
        if kind == 5 {
            return None;
        }
        let width = (pen.width * self.matrix().size()).max(self.hair);
        let unit = if pen.wide { width } else { self.hair * 3.0 };
        let dash: Vec<f64> = match kind {
            1 => vec![3.0, 1.0],
            2 => vec![1.0, 1.0],
            3 => vec![3.0, 1.0, 1.0, 1.0],
            4 => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            7 => {
                let by = if pen.wide {
                    self.matrix().size()
                } else {
                    self.hair
                };
                pen.dash.iter().map(|d| d * by / unit).collect()
            }
            _ => Vec::new(),
        };
        Some(Stroke {
            ink: Ink::Plain(pen.color, 1.0),
            width,
            dash: dash.into_iter().map(|d| d * unit).collect(),
            cap: match pen.style & 0xF00 {
                0x100 => "square",
                0x200 => "butt",
                _ => "round",
            },
            join: match pen.style & 0xF000 {
                0x1000 => "bevel",
                0x2000 => "miter",
                _ => "round",
            },
            miter: self.state.miter,
        })
    }

    /// What the brush at work fills with.
    fn ink(&mut self, brush: &Brush) -> Ink {
        match brush {
            Brush::None => Ink::None,
            Brush::Plain(c) => Ink::Plain(*c, 1.0),
            Brush::Hatch(kind, color) => {
                let on = |x: usize, y: usize| match kind {
                    0 => y == 4,
                    1 => x == 4,
                    2 => x == y,
                    3 => x + y == 7,
                    4 => x == 4 || y == 4,
                    _ => x == y || x + y == 7,
                };
                let [r, g, b] = *color;
                let ground = match (self.state.opaque, self.state.ground) {
                    (true, [r, g, b]) => [r, g, b, 255],
                    _ => [0; 4],
                };
                let m = Matrix::scale(self.hair, self.hair);
                self.sheet
                    .hatch((false, *kind), [[r, g, b, 255], ground], &m, on)
                    .map_or(Ink::Plain(*color, 1.0), Ink::Named)
            }
            Brush::Tile(map, two) => {
                let two = two.then_some([self.state.text_color, self.state.ground]);
                let m = Matrix::scale(self.hair, self.hair);
                let first = map.data.first().map_or([0; 3], |c| [c[0], c[1], c[2]]);
                self.sheet
                    .tile(map, two, &m)
                    .map_or(Ink::Plain(first, 1.0), Ink::Named)
            }
        }
    }

    pub fn clip_id(&self) -> Option<usize> {
        self.state.clip.as_ref().map(|c| c.id)
    }

    /// Draws an outline, or adds it to the one that is being collected.
    pub fn draw(&mut self, trace: Trace, fill: bool, line: bool) {
        if let Some(path) = &mut self.path {
            if path.d.len() + trace.d.len() > MAX_TRACE {
                self.sheet.note("an outline with too many corners");
                return;
            }
            self.sheet.spend(trace.d.len() + 100);
            path.join(&trace);
            return;
        }
        self.paint(&trace, fill, line);
    }

    /// Draws an outline with the brush and the pen at work.
    pub fn paint(&mut self, trace: &Trace, fill: bool, line: bool) {
        let brush = if fill {
            self.state.brush.clone()
        } else {
            Brush::None
        };
        let mut ink = self.ink(&brush);
        let mut stroke = line.then(|| self.stroke()).flatten();
        // How the colours meet those that are there.
        let mut blend = None;
        let mut change: Option<fn(Rgb) -> Rgb> = None;
        match self.state.rop {
            1 => change = Some(|_| [0; 3]),
            16 => change = Some(|_| [255; 3]),
            11 => return,
            4 => change = Some(|c| c.map(|v| 255 - v)),
            6 => {
                change = Some(|_| [255; 3]);
                blend = Some("x-xor");
            }
            7 => blend = Some("x-xor"),
            10 => {
                change = Some(|c| c.map(|v| 255 - v));
                blend = Some("x-xor");
            }
            9 => blend = Some("multiply"),
            15 => blend = Some("screen"),
            13 => {}
            _ => self.sheet.note("a rare way of mixing colours"),
        }
        self.sheet.paper |= blend == Some("x-xor");
        if let Some(change) = change {
            for i in [Some(&mut ink), stroke.as_mut().map(|s| &mut s.ink)] {
                if let Some(Ink::Plain(c, _)) = i {
                    *c = change(*c);
                }
            }
        }
        let clip = self.clip_id();
        self.sheet
            .shape(trace, (&ink, self.state.even), stroke.as_ref(), clip, blend);
    }

    /// Lines from point to point, from the place of the pen if `on`.
    pub fn lines(&mut self, points: &[Point], on: bool, closed: bool) {
        let m = self.matrix();
        let mut t = Trace::default();
        if on {
            self.begin_at_pen(&mut t);
        }
        for p in points {
            let q = m.apply(p.0, p.1);
            if t.is_empty() && !on {
                t.move_to(q);
            } else {
                t.line_to(q);
            }
        }
        if on && let Some(p) = points.last() {
            self.state.at = *p;
        }
        if closed {
            t.close();
        }
        self.draw(t, closed, true);
    }

    /// Goes to where the pen is, unless the outline already ends there.
    fn begin_at_pen(&self, t: &mut Trace) {
        let p = self.point(self.state.at);
        let there = self.path.as_ref().is_some_and(|path| {
            !path.is_empty()
                && !path.d.ends_with('Z')
                && (path.at.0 - p.0).hypot(path.at.1 - p.1) < 1.0e-6
        });
        if !there {
            t.move_to(p);
        }
    }

    /// Curves with two points that pull for every point.
    pub fn curves(&mut self, points: &[Point], on: bool) {
        let m = self.matrix();
        let mut t = Trace::default();
        let mut rest = points;
        if on {
            self.begin_at_pen(&mut t);
        } else if let Some((first, more)) = points.split_first() {
            t.move_to(m.apply(first.0, first.1));
            rest = more;
        }
        for c in rest.as_chunks::<3>().0 {
            let [a, b, p] = c.map(|p| m.apply(p.0, p.1));
            t.cubic_to(a, b, p);
        }
        if on && let Some(p) = points.last() {
            self.state.at = *p;
        }
        self.draw(t, false, true);
    }

    /// Several closed or open figures at once.
    pub fn figures(&mut self, list: &[Vec<Point>], closed: bool) {
        let m = self.matrix();
        let mut t = Trace::default();
        for points in list {
            for (i, p) in points.iter().enumerate() {
                let q = m.apply(p.0, p.1);
                if i == 0 {
                    t.move_to(q);
                } else {
                    t.line_to(q);
                }
            }
            if closed {
                t.close();
            }
        }
        self.draw(t, closed, true);
    }

    pub fn boxed(&self, [l, t, r, b]: [f64; 4]) -> Trace {
        let m = self.matrix();
        let mut out = Trace::default();
        out.polygon(&[(l, t), (r, t), (r, b), (l, b)].map(|p| m.apply(p.0, p.1)));
        out
    }

    pub fn rectangle(&mut self, at: [f64; 4]) {
        let t = self.boxed(at);
        self.draw(t, true, true);
    }

    /// A rectangle with corners that are quarters of an ellipse so wide and
    /// so high.
    pub fn rounded(&mut self, [l, t, r, b]: [f64; 4], (w, h): Point) {
        let m = self.matrix();
        let (l, r) = (l.min(r), l.max(r));
        let (t, b) = (t.min(b), t.max(b));
        let rx = (w.abs() / 2.0).min((r - l) / 2.0);
        let ry = (h.abs() / 2.0).min((b - t) / 2.0);
        let mut out = Trace::default();
        for (x, y, from) in [
            (r - rx, t + ry, -90.0),
            (r - rx, b - ry, 0.0),
            (l + rx, b - ry, 90.0),
            (l + rx, t + ry, 180.0),
        ] {
            let mut p = Vec::new();
            arc(&m, (x, y), (rx, ry), from, 90.0, &mut p);
            curve(&mut out, &p);
        }
        out.close();
        self.draw(out, true, true);
    }

    pub fn ellipse(&mut self, [l, t, r, b]: [f64; 4]) {
        let mut p = Vec::new();
        let middle = ((l + r) / 2.0, (t + b) / 2.0);
        arc(
            &self.matrix(),
            middle,
            ((r - l) / 2.0, (b - t) / 2.0),
            0.0,
            360.0,
            &mut p,
        );
        let mut out = Trace::default();
        curve(&mut out, &p);
        out.close();
        self.draw(out, true, true);
    }

    /// A part of an ellipse: 0 only its line, 1 closed by a straight line,
    /// 2 through the middle, 3 from the place of the pen on.
    pub fn part(&mut self, [l, t, r, b]: [f64; 4], start: Point, end: Point, kind: u8) {
        let middle = ((l + r) / 2.0, (t + b) / 2.0);
        let radii = (((r - l) / 2.0).abs(), ((b - t) / 2.0).abs());
        if radii.0 <= 0.0 || radii.1 <= 0.0 {
            return;
        }
        let angle = |p: Point| {
            ((p.1 - middle.1) / radii.1)
                .atan2((p.0 - middle.0) / radii.0)
                .to_degrees()
        };
        let m = self.matrix();
        let turned = m.0[0] * m.0[3] - m.0[1] * m.0[2] < 0.0;
        let (from, to) = (angle(start), angle(end));
        let mut sweep = (to - from).rem_euclid(360.0);
        if self.state.clockwise == turned {
            sweep -= 360.0;
        }
        if sweep == 0.0 {
            sweep = 360.0;
        }
        self.sweep(middle, radii, from, sweep, kind);
        if kind == 3 {
            self.state.at = end;
        }
    }

    pub fn sweep(&mut self, middle: Point, radii: Point, from: f64, sweep: f64, kind: u8) {
        let m = self.matrix();
        let mut p = Vec::new();
        arc(&m, middle, radii, from, sweep.clamp(-360.0, 360.0), &mut p);
        let mut out = Trace::default();
        if kind == 3 {
            self.begin_at_pen(&mut out);
            out.line_to(p[0]);
        } else if kind == 2 {
            out.move_to(m.apply(middle.0, middle.1));
        }
        curve(&mut out, &p);
        if matches!(kind, 1 | 2) {
            out.close();
        }
        self.draw(out, matches!(kind, 1 | 2), true);
    }

    /// Keeps drawing to an outline: 1 both, 2 one of them, 3 not both, 4
    /// without it, 5 to it alone, 6 to it without what was there.
    pub fn clip(&mut self, trace: &Trace, even: bool, how: u32) {
        let now = self.state.clip.take();
        let within = self.within;
        let alone = |sheet: &mut Sheet, trace: &Trace| Clip {
            id: sheet.clip(trace, even, within),
            trace: (!even || trace.area.is_some()).then(|| Rc::new(trace.clone())),
            single: true,
        };
        // Both figures, of which what lies in one of them counts.
        let apart = |sheet: &mut Sheet, a: &Trace, b: &Trace, within| {
            let mut both = a.clone();
            both.join(b);
            Clip {
                id: sheet.clip(&both, true, within),
                trace: None,
                single: false,
            }
        };
        let sheet = &mut self.sheet;
        self.state.clip = match (how, now) {
            (5, _) | (1, None) => Some(alone(sheet, trace)),
            (1, Some(c)) => Some(match (c.trace.as_ref().and_then(|t| t.area), trace.area) {
                (Some(a), Some(b)) => {
                    let (l, t) = (a[0].max(b[0]), a[1].max(b[1]));
                    let both = [l, t, a[2].min(b[2]).max(l), a[3].min(b[3]).max(t)];
                    if both == a {
                        c
                    } else {
                        alone(sheet, &Trace::upright(both))
                    }
                }
                _ => Clip {
                    id: sheet.clip(trace, even, Some(c.id)),
                    trace: None,
                    single: false,
                },
            }),
            (4, c) => Some(apart(
                sheet,
                &Trace::far(),
                trace,
                c.map(|c| c.id).or(within),
            )),
            (2, Some(Clip { trace: Some(t), .. })) if t.d.len() < MAX_TRACE && !even => {
                let mut both = Trace::clone(&t);
                both.join(trace);
                Some(Clip {
                    id: sheet.clip(&both, false, within),
                    trace: Some(Rc::new(both)),
                    single: false,
                })
            }
            (2, None) => None,
            (3, None) => Some(apart(sheet, &Trace::far(), trace, within)),
            (
                3,
                Some(Clip {
                    trace: Some(t),
                    single: true,
                    ..
                }),
            ) => Some(apart(sheet, &t, trace, within)),
            (6, None) => Some(alone(sheet, &Trace::nothing())),
            (
                6,
                Some(Clip {
                    trace: Some(t),
                    single: true,
                    ..
                }),
            ) => {
                let first = sheet.clip(trace, even, within);
                Some(apart(sheet, &Trace::far(), &t, Some(first)))
            }
            (_, c) => {
                sheet.note("a part that is cut out in a rare way");
                c
            }
        };
    }

    /// Begins a part that is put together from nothing within what drawing
    /// is kept to now; [`Self::release`] ends it.
    pub fn hold(&mut self) -> Held {
        let outer = self.state.clip.take();
        let before = self.within;
        self.within = outer.as_ref().map(|c| c.id).or(before);
        Held { outer, before }
    }

    pub fn release(&mut self, held: Held) {
        self.within = held.before;
        // What is known of it is true only within the outer one.
        self.state.clip = match self.state.clip.take() {
            Some(c) => Some(Clip {
                id: c.id,
                trace: None,
                single: false,
            }),
            None => held.outer,
        };
    }

    pub fn unclip(&mut self) {
        self.state.clip = None;
    }

    /// Text that begins at a point. `steps` is how far it goes on after each
    /// character.
    pub fn text(&mut self, text: &str, at: Point, steps: &[f64]) {
        self.sheet.spend(text.len().saturating_mul(30));
        if self.sheet.is_full() {
            return;
        }
        let font = self.state.font.clone();
        let follows = self.state.align & 1 != 0;
        let at = if follows { self.state.at } else { at };
        let (line, rise) = crate::line_of(&font.family);
        let size = match font.height {
            0.0 => 12.0 * self.per_mm.1 * 25.4 / 72.0 / self.matrix().size().max(1.0e-9),
            h if h < 0.0 => -h,
            h => h / line,
        };
        let symbol = font.charset == 2;
        let shown: String = if symbol {
            text.chars()
                .map(|c| crate::slide::symbol(&c.to_string(), &font.family))
                .collect()
        } else {
            text.chars()
                .map(|c| if c == '\t' { ' ' } else { c })
                .collect()
        };
        let family = if symbol { "Arial" } else { &font.family };
        let count = shown.chars().count();
        // Joined letters are set by the font alone.
        let joined = shown.chars().any(|c| ('\u{590}'..='\u{109F}').contains(&c));
        let steps = if steps.len() >= count {
            &steps[..count]
        } else {
            &[]
        };
        let width = if steps.is_empty() {
            crate::text::width_in(&shown, family, size, font.bold, font.italic)
                + self.state.extra * count as f64
        } else {
            steps.iter().sum()
        };
        let align = self.state.align & 6;
        let back = match align {
            2 => width,
            6 => width / 2.0,
            _ => 0.0,
        };
        let down = match self.state.align & 24 {
            24 => 0.0,
            8 => -(line - rise) * size,
            _ => rise * size,
        };
        // Letters stand upright also where the numbers grow upwards.
        let page = self.page();
        let scale = Matrix::scale(page.0[0].abs(), page.0[3].abs());
        let mut world = self.state.world;
        (world.0[4], world.0[5]) = (0.0, 0.0);
        let (x, y) = self.point(at);
        let m = Matrix::shift(x, y)
            .then_inner(scale)
            .then_inner(world)
            .then_inner(Matrix::turn(-font.turn / 10.0, 0.0, 0.0))
            .then_inner(Matrix::shift(-back, down));
        let clip = self.clip_id();
        if self.state.opaque && self.path.is_none() {
            let mut t = Trace::default();
            let (top, bottom) = (-rise * size, (line - rise) * size);
            t.polygon(
                &[(0.0, top), (width, top), (width, bottom), (0.0, bottom)]
                    .map(|p| m.apply(p.0, p.1)),
            );
            let ink = Ink::Plain(self.state.ground, 1.0);
            self.sheet.shape(&t, (&ink, false), None, clip, None);
        }
        if self.path.is_some() {
            self.sheet.note("text that is the outline of something");
        }
        let mut places = Vec::new();
        if joined && !steps.is_empty() || self.state.extra == 0.0 && steps.is_empty() {
            // As the font sets it.
        } else if steps.is_empty() {
            let mut x = 0.0;
            for c in shown.chars() {
                places.push(x);
                let one = c.to_string();
                x += crate::text::width_in(&one, family, size, font.bold, font.italic)
                    + self.state.extra;
            }
        } else {
            let mut x = 0.0;
            for s in steps {
                places.push(x);
                x += s;
            }
        }
        self.sheet.words(
            &Words {
                text: &shown,
                places,
                family,
                size,
                bold: font.bold,
                italic: font.italic,
                underline: font.underline,
                strike: font.strike,
                anchor: "start",
                color: self.state.text_color,
                opacity: 1.0,
            },
            &m,
            clip,
        );
        if follows {
            self.state.at.0 += width - back;
        }
    }

    /// Fills a box without the pen.
    pub fn fill(&mut self, at: [f64; 4], brush: &Brush, blend: Option<&'static str>) {
        let ink = self.ink(brush);
        let t = self.boxed(at);
        self.sheet.paper |= blend == Some("x-xor");
        let clip = self.clip_id();
        self.sheet.shape(&t, (&ink, false), None, clip, blend);
    }

    /// Fills several boxes.
    pub fn fill_all(&mut self, list: &[[f64; 4]], brush: &Brush, blend: Option<&'static str>) {
        if matches!(brush, Brush::None) {
            return;
        }
        for one in list {
            if self.sheet.is_full() {
                return;
            }
            self.fill(*one, brush, blend);
        }
    }

    /// Copies a bitmap, or fills with the brush where there is none.
    pub fn blit(&mut self, map: Option<Content>, how: &Blit) {
        let [x, y, w, h] = how.to;
        if w == 0.0 || h == 0.0 {
            return;
        }
        let area = [x, y, x + w, y + h];
        let Some(map) = map else {
            let brush = self.state.brush.clone();
            match how.rop >> 16 & 0xFF {
                0x00 => self.fill(area, &Brush::Plain([0; 3]), None),
                0xFF => self.fill(area, &Brush::Plain([255; 3]), None),
                0xF0 => self.fill(area, &brush, None),
                0x5A => self.fill(area, &brush, Some("x-xor")),
                0x55 => self.fill(area, &Brush::Plain([255; 3]), Some("x-xor")),
                0xA0 => self.fill(area, &brush, Some("multiply")),
                0xFA => self.fill(area, &brush, Some("screen")),
                0xAA => {}
                _ => self.sheet.note("a rare way of mixing colours"),
            }
            return;
        };
        let m = self.matrix().then_inner(Matrix([w, 0.0, 0.0, h, x, y]));
        self.lay(Cow::Owned(map), how.from, how.rop, &m, 1.0);
    }

    /// Lays a bitmap on the sheet: `m` is where the unit square goes.
    pub fn lay(
        &mut self,
        map: Cow<'_, Content>,
        from: Option<[f64; 4]>,
        rop: u32,
        m: &Matrix,
        opacity: f64,
    ) {
        let clip = self.clip_id();
        match &*map {
            Content::Pixels(b) => {
                self.sheet.spend(b.width + b.height);
                if self.sheet.is_full() {
                    return;
                }
            }
            Content::Png(d) => return self.sheet.picture("png", d, m, opacity, clip, None),
            Content::Jpeg(d) => return self.sheet.picture("jpeg", d, m, opacity, clip, None),
        }
        let mut m = *m;
        let (part, flip) = match (map, from) {
            (map, Some(from)) => cut(map, from),
            (map, None) => (pixels(map), (false, false)),
        };
        let Some(mut map) = part else {
            return;
        };
        self.sheet.spend(map.data.len());
        {
            for (turned, f) in [
                (flip.0, Matrix([-1.0, 0.0, 0.0, 1.0, 1.0, 0.0])),
                (flip.1, Matrix([1.0, 0.0, 0.0, -1.0, 0.0, 1.0])),
            ] {
                if turned {
                    m = m.then_inner(f);
                }
            }
        }
        let mut blend = None;
        let ink = match self.state.brush {
            Brush::Plain(c) | Brush::Hatch(_, c) => c,
            _ => [0; 3],
        };
        let dark = |p: &[u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) < 384;
        let plain = map
            .data
            .iter()
            .all(|p| p[..3] == [0; 3] || p[..3] == [255; 3]);
        match rop >> 16 & 0xFF {
            0xCC | 0xC0 => {}
            0x33 => {
                for p in &mut map.data {
                    *p = [255 - p[0], 255 - p[1], 255 - p[2], p[3]];
                }
            }
            // White lets through what is there, black covers it: a mask.
            0x88 if plain => {
                for p in &mut map.data {
                    p[3] = if dark(p) { 255 } else { 0 };
                }
            }
            0x88 => blend = Some("multiply"),
            // Where the mask made room, the picture is put; elsewhere it is
            // black.
            0xEE | 0x66 => {
                for p in &mut map.data {
                    if p[..3] == [0; 3] {
                        p[3] = 0;
                    }
                }
            }
            0xBB => {
                for p in &mut map.data {
                    let light = p[..3] == [255; 3];
                    *p = [
                        255 - p[0],
                        255 - p[1],
                        255 - p[2],
                        if light { 0 } else { 255 },
                    ];
                }
            }
            // The colour of the brush where the bitmap is dark, or light.
            0xB8 | 0xE2 => {
                let on_dark = rop >> 16 & 0xFF == 0xB8;
                for p in &mut map.data {
                    let shown = dark(p) == on_dark;
                    *p = [ink[0], ink[1], ink[2], if shown { 255 } else { 0 }];
                }
            }
            0x00 => map.data.fill([0, 0, 0, 255]),
            0xFF => map.data.fill([255; 4]),
            0xAA => return,
            _ => self.sheet.note("a rare way of mixing colours"),
        }
        if let Some(png) = self.sheet.png(&map) {
            self.sheet.picture("png", &png, &m, opacity, clip, blend);
        }
    }
}

/// A part of a bitmap, and whether it is mirrored across or down.
fn cut(map: Cow<'_, Content>, [x, y, w, h]: [f64; 4]) -> (Option<Bitmap>, (bool, bool)) {
    let Content::Pixels(all) = &*map else {
        return (None, (false, false));
    };
    let flip = (w < 0.0, h < 0.0);
    let span = |at: f64, long: f64, most: usize| {
        let (a, b) = (at.min(at + long), at.max(at + long));
        let most = most as f64;
        (
            a.clamp(0.0, most) as usize,
            b.ceil().clamp(0.0, most) as usize,
        )
    };
    let (l, r) = span(x, w, all.width);
    let (t, b) = span(y, h, all.height);
    if r <= l || b <= t {
        return (None, flip);
    }
    if (l, t, r, b) == (0, 0, all.width, all.height) {
        return (pixels(map), flip);
    }
    let rows = all.data.chunks_exact(all.width).skip(t).take(b - t);
    let part = Bitmap {
        width: r - l,
        height: b - t,
        data: rows.flat_map(|row| &row[l..r]).copied().collect(),
    };
    (Some(part), flip)
}

fn pixels(map: Cow<'_, Content>) -> Option<Bitmap> {
    match map {
        Cow::Owned(Content::Pixels(b)) => Some(b),
        Cow::Borrowed(Content::Pixels(b)) => Some(b.clone()),
        _ => None,
    }
}

/// Adds a point and the curves behind it.
pub fn curve(t: &mut Trace, p: &[Point]) {
    let Some((first, rest)) = p.split_first() else {
        return;
    };
    if t.is_empty() {
        t.move_to(*first);
    } else if (t.at.0 - first.0).hypot(t.at.1 - first.1) > 1.0e-6 {
        t.line_to(*first);
    }
    for c in rest.as_chunks::<3>().0 {
        t.cubic_to(c[0], c[1], c[2]);
    }
}

impl Object {
    fn pen(self) -> Option<Pen> {
        match self {
            Self::Pen(p) => Some(p),
            _ => None,
        }
    }
}

/// The pens and brushes Windows has ready.
pub fn stock(which: u32) -> Option<Object> {
    let pen = |style: u32, color: Rgb| {
        Object::Pen(Pen {
            style,
            width: 0.0,
            color,
            dash: Vec::new(),
            wide: false,
        })
    };
    let plain = |v: u8| Object::Brush(Brush::Plain([v; 3]));
    Some(match which {
        0 => plain(255),
        1 => plain(192),
        2 => plain(128),
        3 => plain(64),
        4 => plain(0),
        5 => Object::Brush(Brush::None),
        6 => pen(0, [255; 3]),
        7 => pen(0, [0; 3]),
        8 => pen(5, [0; 3]),
        18 => plain(255),
        19 => pen(0, [0; 3]),
        10..=14 | 16 | 17 => {
            let fixed = matches!(which, 10 | 11 | 16);
            Object::Font(Font {
                height: 0.0,
                turn: 0.0,
                bold: which == 13,
                italic: false,
                underline: false,
                strike: false,
                charset: 0,
                family: if fixed { "Courier New" } else { "Arial" }.into(),
            })
        }
        _ => return None,
    })
}

/// A brush made of a bitmap.
pub fn tile(
    sheet: &mut Sheet,
    head: &[u8],
    bits: Option<&[u8]>,
    indexed: bool,
    two: bool,
) -> Brush {
    match sheet.bitmap(head, bits, indexed) {
        Some(Content::Pixels(map)) if map.data.len() <= 1 << 20 => Brush::Tile(Rc::new(map), two),
        _ => Brush::Plain([128; 3]),
    }
}
