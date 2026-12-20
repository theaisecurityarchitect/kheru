//! The records of GDI+, which an EMF may hold within its comments. They are
//! read where a file has nothing else.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;
use std::time::Instant;

use super::dib::{Bitmap, Content};
use super::play::Player;
use super::{Bytes, Ink, MAX_RECORDS, Point, Sheet, Stroke, Trace, Words, num};
use crate::canvas::Matrix;

/// The most bytes of one object that comes in parts.
const MAX_OBJECT: usize = 64 << 20;
/// How deep the parts of a region may lie within each other.
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone)]
enum Object {
    Brush(Brush),
    Pen(Pen),
    Path(Path),
    Region(Region),
    Image(Content),
    Font(Font),
    Format(Format),
}

#[derive(Debug, Clone)]
enum Brush {
    Plain(u32),
    Hatch(u32, u32, u32),
    Tile(Rc<Bitmap>, Matrix),
    /// From the left to the right edge of a box.
    Line {
        area: [f64; 4],
        m: Matrix,
        stops: Vec<(f64, u32)>,
        spread: bool,
    },
    /// From the edge of a box to its middle.
    Middle {
        area: [f64; 4],
        center: Point,
        m: Matrix,
        stops: Vec<(f64, u32)>,
    },
}

#[derive(Debug, Clone)]
struct Pen {
    width: f64,
    unit: u32,
    cap: &'static str,
    join: &'static str,
    miter: f64,
    dash: Vec<f64>,
    brush: Brush,
    arrows: bool,
}

#[derive(Debug, Clone)]
struct Path {
    points: Vec<Point>,
    kinds: Vec<u8>,
}

#[derive(Debug, Clone)]
enum Region {
    Box([f64; 4]),
    Path(Path),
    Nothing,
    All,
    Both(u32, Rc<(Region, Region)>),
}

#[derive(Debug, Clone)]
struct Font {
    size: f64,
    unit: u32,
    style: u32,
    family: String,
}

#[derive(Debug, Clone, Copy, Default)]
struct Format {
    flags: u32,
    across: u32,
    down: u32,
}

/// Bytes read one after the other.
struct Reader<'a> {
    from: Bytes<'a>,
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(from: &'a [u8]) -> Self {
        Self {
            from: Bytes(from),
            at: 0,
        }
    }
    fn u32(&mut self) -> Option<u32> {
        self.at += 4;
        self.from.u32(self.at - 4)
    }
    fn f32(&mut self) -> Option<f64> {
        self.at += 4;
        self.from.f32(self.at - 4)
    }
    fn u16(&mut self) -> Option<u16> {
        self.at += 2;
        self.from.u16(self.at - 2)
    }
    fn short(&mut self) -> Option<f64> {
        self.u16().map(|v| v.cast_signed().into())
    }
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let part = self.from.part(self.at, length)?;
        self.at += length;
        Some(part)
    }
    fn rest(&self) -> &'a [u8] {
        self.from.from(self.at).0
    }
    /// How many there are of something that takes at least a byte.
    fn count(&mut self) -> Option<usize> {
        self.u32()
            .map(|v| v as usize)
            .filter(|v| *v <= self.rest().len())
    }
    fn floats(&mut self, count: usize) -> Option<Vec<f64>> {
        (0..count).map(|_| self.f32()).collect()
    }
    fn matrix(&mut self) -> Option<Matrix> {
        let v = self.floats(6)?;
        Some(Matrix([v[0], v[1], v[2], v[3], v[4], v[5]]))
    }
    /// Left, top, width and height, in short numbers if `packed`.
    fn area(&mut self, packed: bool) -> Option<[f64; 4]> {
        let mut out = [0.0; 4];
        for v in &mut out {
            *v = if packed { self.short()? } else { self.f32()? };
        }
        Some(out)
    }
    /// A number of 7 or 15 bits.
    fn tiny(&mut self) -> Option<f64> {
        let first = *self.take(1)?.first()?;
        let v = if first & 0x80 == 0 {
            i32::from(first << 1) << 24 >> 25
        } else {
            let second = *self.take(1)?.first()?;
            (i32::from(first & 0x7F) << 8 | i32::from(second)) << 17 >> 17
        };
        Some(v.into())
    }
    fn points(&mut self, count: usize, flags: u32) -> Option<Vec<Point>> {
        let mut at = (0.0, 0.0);
        (0..count)
            .map(|_| {
                if flags & 0x800 != 0 {
                    at = (at.0 + self.tiny()?, at.1 + self.tiny()?);
                    Some(at)
                } else if flags & 0x4000 != 0 {
                    Some((self.short()?, self.short()?))
                } else {
                    Some((self.f32()?, self.f32()?))
                }
            })
            .collect()
    }
    fn text(&mut self, count: usize) -> Option<String> {
        let units: Option<Vec<u16>> = (0..count).map(|_| self.u16()).collect();
        Some(String::from_utf16_lossy(&units?))
    }
}

fn path(r: &mut Reader) -> Option<Path> {
    r.u32()?;
    let count = r.count()?;
    let flags = r.u32()?;
    let points = r.points(count, flags)?;
    let kinds = if flags & 0x1000 != 0 {
        let mut kinds = Vec::new();
        while kinds.len() < count {
            let two = r.take(2)?;
            let n = usize::from(two[0] & 0x3F).max(1);
            kinds.extend(std::iter::repeat_n(two[1], n.min(count - kinds.len())));
        }
        kinds
    } else {
        r.take(count)?.to_vec()
    };
    Some(Path { points, kinds })
}

fn image(data: &[u8], room: &mut usize) -> Option<Content> {
    let mut r = Reader::new(data);
    r.u32()?;
    if r.u32()? != 1 {
        return None;
    }
    let (w, h, stride, format, kind) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
    let bits = r.rest();
    if kind == 1 {
        return match bits {
            [0x89, b'P', b'N', b'G', ..] => Some(Content::Png(bits.to_vec())),
            [0xFF, 0xD8, ..] => Some(Content::Jpeg(bits.to_vec())),
            // The head of the file goes before that of the bitmap.
            [b'B', b'M', ..] => {
                let from = Bytes(bits).u32(10)? as usize;
                super::dib::read(bits.get(14..)?, Some(bits.get(from..)?), false, room)
            }
            _ => None,
        };
    }
    let (w, h, stride) = (w as usize, h as usize, stride.cast_signed());
    if w == 0 || h == 0 || w.checked_mul(h)? > (*room).min(64_000_000) {
        return None;
    }
    let pitch = stride.unsigned_abs() as usize;
    let step = (format >> 8 & 0xFF) as usize / 8;
    let multiplied = format & 0x8_0000 != 0;
    let alpha = format & 0x4_0000 != 0;
    if !matches!(step, 3 | 4) || pitch < w * step {
        return None;
    }
    if bits.len() < pitch.checked_mul(h - 1)?.checked_add(w * step)? {
        return None;
    }
    *room -= w * h;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let line = bits.get(y * pitch..)?;
        for p in line.get(..w * step)?.chunks_exact(step) {
            let a = if alpha { p[3] } else { 255 };
            let full = |v: u8| {
                if multiplied && a > 0 {
                    (u32::from(v) * 255 / u32::from(a)).min(255) as u8
                } else {
                    v
                }
            };
            out.push([full(p[2]), full(p[1]), full(p[0]), a]);
        }
    }
    Some(Content::Pixels(Bitmap {
        width: w,
        height: h,
        data: out,
    }))
}

/// A mean of two colours.
fn between(a: u32, b: u32, t: f64) -> u32 {
    let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
    let mix = |i: usize| (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t).round() as u8;
    u32::from_le_bytes([mix(0), mix(1), mix(2), mix(3)])
}

/// The colours of a gradient, as the bits say which parts follow.
fn stops(r: &mut Reader, flags: u32, ends: (u32, u32)) -> Option<Vec<(f64, u32)>> {
    if flags & 4 != 0 {
        let n = r.count()?;
        let at = r.floats(n)?;
        let colors: Option<Vec<u32>> = (0..n).map(|_| r.u32()).collect();
        return Some(at.into_iter().zip(colors?).collect());
    }
    if flags & 8 != 0 {
        let n = r.count()?;
        let (at, share) = (r.floats(n)?, r.floats(n)?);
        let one = |(at, t): (f64, f64)| (at, between(ends.0, ends.1, t.clamp(0.0, 1.0)));
        return Some(at.into_iter().zip(share).map(one).collect());
    }
    Some(vec![(0.0, ends.0), (1.0, ends.1)])
}

fn brush(r: &mut Reader, room: &mut usize) -> Option<Brush> {
    r.u32()?;
    Some(match r.u32()? {
        0 => Brush::Plain(r.u32()?),
        1 => Brush::Hatch(r.u32()?, r.u32()?, r.u32()?),
        2 => {
            let flags = r.u32()?;
            r.u32()?;
            let m = if flags & 2 != 0 {
                r.matrix()?
            } else {
                Matrix::ONE
            };
            let map = match image(r.rest(), room)? {
                Content::Pixels(b) => b,
                Content::Png(d) | Content::Jpeg(d) => decoded(&d, room)?,
            };
            Brush::Tile(Rc::new(map), m)
        }
        3 => {
            let flags = r.u32()?;
            r.u32()?;
            let middle = r.u32()?;
            let center = (r.f32()?, r.f32()?);
            let n = r.count()?;
            let around: Option<Vec<u32>> = (0..n).map(|_| r.u32()).collect();
            let edge = around?.first().copied().unwrap_or(middle);
            let points = if flags & 1 != 0 {
                let size = r.count()?;
                path(&mut Reader::new(r.take(size)?))?.points
            } else {
                let n = r.count()?;
                r.points(n, 0)?
            };
            let m = if flags & 2 != 0 {
                r.matrix()?
            } else {
                Matrix::ONE
            };
            let reach = points
                .iter()
                .fold(None, |b, p| Some(super::around(b, *p)))?;
            Brush::Middle {
                area: reach,
                center,
                m,
                stops: stops(r, flags, (edge, middle))?,
            }
        }
        4 => {
            let flags = r.u32()?;
            let wrap = r.u32()?;
            let area = r.area(false)?;
            let ends = (r.u32()?, r.u32()?);
            r.at += 8;
            let m = if flags & 2 != 0 {
                r.matrix()?
            } else {
                Matrix::ONE
            };
            Brush::Line {
                area,
                m,
                stops: stops(r, flags, ends)?,
                spread: matches!(wrap, 1 | 3),
            }
        }
        _ => return None,
    })
}

/// The pixels of a picture file, the colours not multiplied.
fn decoded(data: &[u8], room: &mut usize) -> Option<Bitmap> {
    let info = kheru_ooxml::image::sniff(data, 8192, &Default::default()).ok()?;
    *room = room.checked_sub(info.width as usize * info.height as usize)?;
    let p = crate::pixels::Pixels::read(data, &info).ok()?;
    Some(Bitmap {
        width: p.width,
        height: p.height,
        data: p
            .data
            .iter()
            .map(|c| {
                let a = u32::from(c[3]).max(1);
                let full = |v: u8| (u32::from(v) * 255 / a).min(255) as u8;
                [full(c[0]), full(c[1]), full(c[2]), c[3]]
            })
            .collect(),
    })
}

fn pen(r: &mut Reader, room: &mut usize) -> Option<Pen> {
    r.u32()?;
    r.u32()?;
    let flags = r.u32()?;
    let unit = r.u32()?;
    let mut p = Pen {
        width: r.f32()?,
        unit,
        cap: "butt",
        join: "miter",
        miter: 10.0,
        dash: Vec::new(),
        brush: Brush::Plain(0xFF00_0000),
        arrows: false,
    };
    if flags & 1 != 0 {
        r.matrix()?;
    }
    for bit in [2, 4] {
        if flags & bit != 0 {
            let cap = r.u32()?;
            p.arrows |= cap & 0x10 != 0 && cap != 0x10 || cap == 0xFF;
            p.cap = match cap {
                1 => "square",
                2 | 3 => "round",
                _ => p.cap,
            };
        }
    }
    if flags & 8 != 0 {
        p.join = match r.u32()? {
            1 => "bevel",
            2 => "round",
            _ => "miter",
        };
    }
    if flags & 0x10 != 0 {
        p.miter = r.f32()?;
    }
    if flags & 0x20 != 0 {
        p.dash = match r.u32()? {
            1 => vec![3.0, 1.0],
            2 => vec![1.0, 1.0],
            3 => vec![3.0, 1.0, 1.0, 1.0],
            4 => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            _ => Vec::new(),
        };
    }
    if flags & 0x40 != 0 {
        let cap = r.u32()?;
        // Dashes have ends of their own.
        if flags & 0x120 != 0 && !(p.dash.is_empty() && flags & 0x100 == 0) {
            p.cap = if cap == 2 { "round" } else { "butt" };
        }
    } else if !p.dash.is_empty() || flags & 0x100 != 0 {
        p.cap = "butt";
    }
    if flags & 0x80 != 0 {
        r.f32()?;
    }
    if flags & 0x100 != 0 {
        let n = r.count()?.min(64);
        p.dash = r.floats(n)?;
    }
    if flags & 0x200 != 0 {
        r.u32()?;
    }
    if flags & 0x400 != 0 {
        let n = r.count()?;
        r.floats(n)?;
    }
    for bit in [0x800, 0x1000] {
        if flags & bit != 0 {
            let n = r.count()?;
            r.take(n)?;
            p.arrows = true;
        }
    }
    p.brush = brush(r, room)?;
    Some(p)
}

fn region(r: &mut Reader, depth: usize) -> Option<Region> {
    Some(match r.u32()? {
        how @ 1..=5 if depth < MAX_DEPTH => {
            let a = region(r, depth + 1)?;
            Region::Both(how, Rc::new((a, region(r, depth + 1)?)))
        }
        0x1000_0000 => Region::Box(r.area(false)?),
        0x1000_0001 => {
            let size = r.count()?;
            Region::Path(path(&mut Reader::new(r.take(size)?))?)
        }
        0x1000_0002 => Region::Nothing,
        0x1000_0003 => Region::All,
        _ => return None,
    })
}

fn object(kind: u32, data: &[u8], room: &mut usize) -> Option<Object> {
    let mut r = Reader::new(data);
    Some(match kind {
        1 => Object::Brush(brush(&mut r, room)?),
        2 => Object::Pen(pen(&mut r, room)?),
        3 => Object::Path(path(&mut r)?),
        4 => {
            r.u32()?;
            r.u32()?;
            Object::Region(region(&mut r, 0)?)
        }
        5 => Object::Image(image(data, room)?),
        6 => {
            r.u32()?;
            let (size, unit, style) = (r.f32()?, r.u32()?, r.u32()?);
            r.u32()?;
            // No name of a typeface is longer.
            let n = r.count()?.min(100);
            Object::Font(Font {
                size,
                unit,
                style,
                family: r.text(n)?,
            })
        }
        7 => {
            r.u32()?;
            let flags = r.u32()?;
            r.u32()?;
            Object::Format(Format {
                flags,
                across: r.u32()?,
                down: r.u32()?,
            })
        }
        _ => return None,
    })
}

struct Plus {
    /// Holds the sheet and what drawing is kept to.
    p: Player,
    world: Matrix,
    page: f64,
    per_inch: f64,
    objects: HashMap<u32, Rc<Object>>,
    saved: Vec<(u32, super::play::State, Matrix, f64)>,
    /// An object that comes in parts.
    parts: Vec<u8>,
    /// Draws the plain records that stand between those of GDI+.
    plain: Option<Box<Player>>,
    /// Whether such may follow.
    open: bool,
}

/// Draws the records of GDI+ if the file says that they are all it holds.
/// Between them plain ones may stand where a program asked for it.
pub fn read<'a>(
    records: impl Iterator<Item = (u32, Bytes<'a>)>,
    per_mm: Point,
    end: Option<Instant>,
) -> Option<Sheet> {
    let mut player: Option<Plus> = None;
    let mut seen = 0;
    for (kind, record) in records {
        if player.as_ref().is_some_and(|p| p.p.sheet.is_full()) || kind == 14 {
            break;
        }
        let Some(data) = super::emf::comment(kind, record) else {
            if let Some(p) = player.as_mut().filter(|p| p.open) {
                p.plain(kind, record, (per_mm, end));
            }
            continue;
        };
        if let Some(p) = &mut player {
            p.open = false;
        }
        let mut at = 0;
        loop {
            let b = Bytes(data);
            let (Some(kind), Some(flags)) = (b.u16(at), b.u16(at + 2)) else {
                break;
            };
            let (Some(size), Some(length)) = (b.place(at + 4), b.place(at + 8)) else {
                break;
            };
            let Some(body) = b.part(at + 12, length) else {
                break;
            };
            if size < 12 || seen > MAX_RECORDS {
                break;
            }
            seen += 1;
            at += size;
            match &mut player {
                None => {
                    // The first one says whether the same is drawn by plain
                    // records too.
                    if kind != 0x4001 || flags & 1 != 0 {
                        return None;
                    }
                    let mut p = Player::new(1.0, per_mm, end);
                    p.state.even = true;
                    player = Some(Plus {
                        p,
                        world: Matrix::ONE,
                        page: 1.0,
                        per_inch: Bytes(body)
                            .u32(8)
                            .filter(|v| *v > 0)
                            .map_or(96.0, f64::from),
                        objects: HashMap::new(),
                        saved: Vec::new(),
                        parts: Vec::new(),
                        plain: None,
                        open: false,
                    });
                }
                Some(p) if !p.p.sheet.is_full() => {
                    let _ = p.step(kind, flags.into(), body);
                }
                Some(_) => break,
            }
        }
    }
    player.map(|p| p.p.sheet)
}

fn colour(c: u32) -> Ink {
    let [b, g, r, a] = c.to_le_bytes();
    Ink::Plain([r, g, b], f64::from(a) / 255.0)
}

impl Path {
    fn trace(&self, m: &Matrix) -> Trace {
        let mut t = Trace::default();
        let mut pulls = Vec::new();
        for (p, kind) in self.points.iter().zip(&self.kinds) {
            let q = m.apply(p.0, p.1);
            match kind & 7 {
                0 => t.move_to(q),
                3 => {
                    pulls.push(q);
                    if let [a, b, c] = pulls[..] {
                        t.cubic_to(a, b, c);
                        pulls.clear();
                    }
                }
                _ => t.line_to(q),
            }
            if kind & 0x80 != 0 && pulls.is_empty() {
                t.close();
            }
        }
        t
    }
}

/// A soft curve through points.
fn soft(points: &[Point], tension: f64, closed: bool) -> Vec<Point> {
    let n = points.len();
    let Some(first) = points.first() else {
        return Vec::new();
    };
    let at = |i: isize| {
        let i = if closed {
            i.rem_euclid(n as isize) as usize
        } else {
            i.clamp(0, n as isize - 1) as usize
        };
        points[i]
    };
    let mut out = vec![*first];
    let count = if closed { n } else { n - 1 };
    for i in 0..count as isize {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let k = tension / 3.0;
        out.push((b.0 + (c.0 - a.0) * k, b.1 + (c.1 - a.1) * k));
        out.push((c.0 - (d.0 - b.0) * k, c.1 - (d.1 - b.1) * k));
        out.push(c);
    }
    out
}

impl Plus {
    /// Draws a plain record on the same sheet, by a state of its own.
    fn plain(&mut self, kind: u32, record: Bytes, (per_mm, end): (Point, Option<Instant>)) {
        let plain = self
            .plain
            .get_or_insert_with(|| Box::new(Player::new(1.0, per_mm, end)));
        std::mem::swap(&mut self.p.sheet, &mut plain.sheet);
        let _ = super::emf::step(plain, kind, record);
        std::mem::swap(&mut self.p.sheet, &mut plain.sheet);
    }

    fn object(&self, id: u32) -> Option<Rc<Object>> {
        self.objects.get(&id).cloned()
    }

    fn matrix(&self) -> Matrix {
        Matrix::scale(self.page, self.page).then_inner(self.world)
    }

    /// Dots of the sheet for one of a unit.
    fn unit(&self, unit: u32) -> f64 {
        match unit {
            3 => self.per_inch / 72.0,
            4 => self.per_inch,
            5 => self.per_inch / 300.0,
            6 => self.per_inch / 25.4,
            _ => 1.0,
        }
    }

    fn ink(&mut self, brush: &Brush) -> Ink {
        let m = self.matrix();
        let sheet = &mut self.p.sheet;
        let write_stops = |out: &mut String, stops: &[(f64, u32)]| {
            for (at, c) in stops {
                let [b, g, r, a] = c.to_le_bytes();
                out.push_str("<stop offset=\"");
                num(out, at.clamp(0.0, 1.0));
                let _ = write!(
                    out,
                    "\" stop-color=\"#{r:02x}{g:02x}{b:02x}\" stop-opacity=\""
                );
                num(out, f64::from(a) / 255.0);
                out.push_str("\"/>");
            }
        };
        match brush {
            Brush::Plain(c) => colour(*c),
            Brush::Hatch(kind, fore, back) => {
                let on = |x: usize, y: usize| match kind {
                    0 => y == 0,
                    1 => x == 0,
                    2 => x == y,
                    3 => x + y == 7,
                    4 => x == 0 || y == 0,
                    5 => x == y || x + y == 7,
                    // Grounds of dots, the more the higher the number.
                    6..=17 => {
                        const ORDER: [u32; 16] =
                            [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
                        let share = [1, 2, 3, 4, 5, 6, 8, 10, 11, 12, 13, 14];
                        ORDER[y % 4 * 4 + x % 4] < share[*kind as usize - 6]
                    }
                    18 | 22 | 24 => (x + 8 - y).is_multiple_of(4),
                    19 | 23 | 25 => (x + y).is_multiple_of(4),
                    26 | 28 | 30 => x.is_multiple_of(4),
                    27 | 29 | 31 => y.is_multiple_of(4),
                    _ => (x / 4 + y / 4).is_multiple_of(2),
                };
                let dot = |c: &u32| {
                    let [b, g, r, a] = c.to_le_bytes();
                    [r, g, b, a]
                };
                sheet
                    .hatch((true, *kind), [dot(fore), dot(back)], &Matrix::ONE, on)
                    .map_or(colour(*fore), Ink::Named)
            }
            Brush::Tile(map, own) => sheet
                .tile(map, None, &m.then_inner(*own))
                .map_or(Ink::None, Ink::Named),
            Brush::Line {
                area: [x, y, w, h],
                m: own,
                stops,
                spread,
            } => {
                let id = sheet.next();
                let out = &mut sheet.defs;
                let _ = write!(
                    out,
                    "<linearGradient id=\"i{id}\" gradientUnits=\"userSpaceOnUse\""
                );
                let middle = y + h / 2.0;
                for (name, v) in [("x1", *x), ("y1", middle), ("x2", x + w), ("y2", middle)] {
                    let _ = write!(out, " {name}=\"");
                    num(out, v);
                    out.push('"');
                }
                if *spread {
                    out.push_str(" spreadMethod=\"reflect\"");
                } else {
                    out.push_str(" spreadMethod=\"repeat\"");
                }
                Sheet::matrix(out, "gradientTransform", &m.then_inner(*own));
                out.push('>');
                write_stops(out, stops);
                out.push_str("</linearGradient>");
                Ink::Named(id)
            }
            Brush::Middle {
                area: [l, t, r, b],
                center,
                m: own,
                stops,
            } => {
                let id = sheet.next();
                let out = &mut sheet.defs;
                let (w, h) = ((r - l) / 2.0, (b - t) / 2.0);
                let _ = write!(
                    out,
                    "<radialGradient id=\"i{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"0\" cy=\"0\" r=\"1\""
                );
                let off = |c: f64, from: f64, half: f64| {
                    if half > 0.0 {
                        ((c - from) / half - 1.0).clamp(-0.99, 0.99)
                    } else {
                        0.0
                    }
                };
                for (name, v) in [("fx", off(center.0, *l, w)), ("fy", off(center.1, *t, h))] {
                    let _ = write!(out, " {name}=\"");
                    num(out, v);
                    out.push('"');
                }
                let place = Matrix([w, 0.0, 0.0, h, l + w, t + h]);
                Sheet::matrix(
                    out,
                    "gradientTransform",
                    &m.then_inner(*own).then_inner(place),
                );
                out.push('>');
                // They are counted from the edge.
                let turned: Vec<(f64, u32)> =
                    stops.iter().rev().map(|(at, c)| (1.0 - at, *c)).collect();
                write_stops(out, &turned);
                out.push_str("</radialGradient>");
                Ink::Named(id)
            }
        }
    }

    /// The brush a record names: a colour, or one of the objects.
    fn named(&mut self, flags: u32, id: u32) -> Ink {
        if flags & 0x8000 != 0 {
            return colour(id);
        }
        match self.object(id).as_deref() {
            Some(Object::Brush(b)) => self.ink(b),
            _ => {
                self.p.sheet.note("a filling of a kind that is not read");
                Ink::None
            }
        }
    }

    fn fill(&mut self, t: &Trace, ink: &Ink, even: bool) {
        let clip = self.p.clip_id();
        self.p.sheet.shape(t, (ink, even), None, clip, None);
    }

    fn line(&mut self, t: &Trace, pen: u32) -> Option<()> {
        let object = self.object(pen & 0xFF)?;
        let Object::Pen(pen) = &*object else {
            return None;
        };
        if pen.arrows {
            self.p.sheet.note("the ends of some lines");
        }
        let by = if pen.unit == 0 {
            self.matrix().size()
        } else {
            self.unit(pen.unit)
        };
        let width = (pen.width * by).max(1.0);
        let stroke = Stroke {
            ink: self.ink(&pen.brush),
            width,
            dash: pen.dash.iter().map(|d| d * width).collect(),
            cap: pen.cap,
            join: pen.join,
            miter: pen.miter,
        };
        let clip = self.p.clip_id();
        self.p
            .sheet
            .shape(t, (&Ink::None, false), Some(&stroke), clip, None);
        Some(())
    }

    fn boxed(&self, [x, y, w, h]: [f64; 4]) -> Trace {
        let m = self.matrix();
        let mut t = Trace::default();
        t.polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| m.apply(p.0, p.1)));
        t
    }

    fn figure(&self, points: &[Point], closed: bool) -> Trace {
        let m = self.matrix();
        let mut t = Trace::default();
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
        t
    }

    fn curves(&self, points: &[Point], closed: bool) -> Trace {
        let m = self.matrix();
        let mut t = Trace::default();
        if let Some((first, rest)) = points.split_first() {
            t.move_to(m.apply(first.0, first.1));
            for c in rest.as_chunks::<3>().0 {
                let [a, b, p] = c.map(|p| m.apply(p.0, p.1));
                t.cubic_to(a, b, p);
            }
        }
        if closed {
            t.close();
        }
        t
    }

    /// An ellipse or a part of it: 0 the line alone, 1 all of it, 2 a piece
    /// of cake.
    fn round(&self, [x, y, w, h]: [f64; 4], from: f64, sweep: f64, kind: u8) -> Trace {
        let mut p = Vec::new();
        let middle = (x + w / 2.0, y + h / 2.0);
        // The angle is that of the ray, not that of the circle behind.
        let true_angle = |a: f64| {
            let (s, c) = a.to_radians().sin_cos();
            let t = (s * w).atan2(c * h).to_degrees();
            t + ((a - t) / 360.0).round() * 360.0
        };
        let (a, b) = if kind == 1 {
            (0.0, 360.0)
        } else {
            (true_angle(from), true_angle(from + sweep))
        };
        super::play::arc(&self.matrix(), middle, (w / 2.0, h / 2.0), a, b - a, &mut p);
        let mut t = Trace::default();
        if kind == 2 {
            let m = self.matrix();
            t.move_to(m.apply(middle.0, middle.1));
        }
        super::play::curve(&mut t, &p);
        if kind > 0 {
            t.close();
        }
        t
    }

    fn cut(&mut self, region: &Region, how: u32) {
        match region {
            Region::Box(b) => {
                let t = self.boxed(*b);
                self.p.clip(&t, false, how);
            }
            Region::Path(path) => {
                let t = path.trace(&self.matrix());
                self.p.clip(&t, true, how);
            }
            Region::All if matches!(how, 5 | 2) => self.p.unclip(),
            Region::All if how == 1 => {}
            Region::All => self.p.clip(&Trace::far(), false, how),
            Region::Nothing => self.p.clip(&Trace::nothing(), false, how),
            Region::Both(join, two) => match how {
                1 if self.p.clip_id().is_some() => {
                    let held = self.p.hold();
                    self.cut(region, 5);
                    self.p.release(held);
                }
                1 | 5 => {
                    self.cut(&two.0, how);
                    self.cut(
                        &two.1,
                        match join {
                            5 => 6,
                            j => *j,
                        },
                    );
                }
                // To what is there, or to this alone.
                _ => self.p.sheet.note("a part that is cut out in a rare way"),
            },
        }
    }

    fn text(&mut self, flags: u32, r: &mut Reader) -> Option<()> {
        let id = r.u32()?;
        let format = match self.object(r.u32()?).as_deref() {
            Some(Object::Format(f)) => *f,
            _ => Format::default(),
        };
        let n = r.count()?;
        let [x, y, w, h] = r.area(false)?;
        let text = r.text(n)?;
        self.p.sheet.spend(n.saturating_mul(30));
        let object = self.object(flags & 0xFF)?;
        let Object::Font(font) = &*object else {
            return None;
        };
        if format.flags & 2 != 0 {
            self.p.sheet.note("text that runs downwards");
        }
        let size = self.size_of(font);
        let (bold, italic) = (font.style & 1 != 0, font.style & 2 != 0);
        let wide = |t: &str| crate::text::width_in(t, &font.family, size, bold, italic);
        let mut lines: Vec<String> = Vec::new();
        for part in text.split(['\n', '\r']).filter(|p| !p.is_empty()) {
            let mut line = String::new();
            let mut used = 0.0;
            for word in part.split_inclusive(' ') {
                if w > 0.0 && format.flags & 0x1000 == 0 {
                    let bare = wide(word.trim_end());
                    if used + bare > w && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        used = 0.0;
                    }
                    used += if word.ends_with(' ') {
                        wide(word)
                    } else {
                        bare
                    };
                }
                line.push_str(word);
            }
            lines.push(line);
            if lines.len() > 10_000 {
                break;
            }
        }
        let (line, rise) = crate::line_of(&font.family);
        let high = line * size * lines.len() as f64;
        let top = match format.down {
            1 => y + (h - high) / 2.0,
            2 => y + h - high,
            _ => y,
        };
        let (anchor, left) = match (format.across, format.flags & 1) {
            (1, _) => ("middle", x + w / 2.0),
            (2, 0) | (0, 1) => ("end", x + w - size / 6.0),
            _ => ("start", x + size / 6.0),
        };
        let ink = self.named(flags, id);
        for (i, text) in lines.iter().enumerate() {
            let at = (left, top + (rise + line * i as f64) * size);
            self.words(text.trim_end(), font, size, at, anchor, &ink, Vec::new());
        }
        Some(())
    }

    /// The size of a font in the numbers of the drawing.
    fn size_of(&self, font: &Font) -> f64 {
        match font.unit {
            0 => font.size,
            u => font.size * self.unit(u) / self.page.max(1.0e-9),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "each says one thing")]
    fn words(
        &mut self,
        text: &str,
        font: &Font,
        size: f64,
        at: Point,
        anchor: &'static str,
        ink: &Ink,
        places: Vec<f64>,
    ) {
        let (color, opacity) = match ink {
            Ink::Plain(c, o) => (*c, *o),
            _ => {
                self.p
                    .sheet
                    .note("text that is filled with more than a colour");
                ([0; 3], 1.0)
            }
        };
        let m = self.matrix().then_inner(Matrix::shift(at.0, at.1));
        let clip = self.p.clip_id();
        self.p.sheet.words(
            &Words {
                text,
                places,
                family: &font.family,
                size,
                bold: font.style & 1 != 0,
                italic: font.style & 2 != 0,
                underline: font.style & 4 != 0,
                strike: font.style & 8 != 0,
                anchor,
                color,
                opacity,
            },
            &m,
            clip,
        );
    }

    fn step(&mut self, kind: u16, flags: u32, body: &[u8]) -> Option<()> {
        self.p.sheet.spend(body.len() + 20);
        let mut r = Reader::new(body);
        let packed = flags & 0x4000 != 0;
        match kind {
            0x4008 => {
                let (id, what) = (flags & 0xFF, flags >> 8 & 0x7F);
                let before = self.p.sheet.room;
                let room = &mut self.p.sheet.room;
                let found = if flags & 0x8000 != 0 {
                    let all = r.place()?;
                    self.parts.extend_from_slice(r.rest());
                    if self.parts.len() > MAX_OBJECT {
                        self.parts.clear();
                        return None;
                    }
                    if self.parts.len() < all {
                        return Some(());
                    }
                    let whole = std::mem::take(&mut self.parts);
                    object(what, &whole, room)
                } else {
                    self.parts.clear();
                    object(what, body, room)
                };
                let read = before - *room;
                self.p.sheet.spend(read.saturating_mul(2));
                match found {
                    Some(o) => {
                        self.objects.insert(id, Rc::new(o));
                    }
                    None => {
                        self.objects.remove(&id);
                        if what == 5 {
                            self.p
                                .sheet
                                .note("a bitmap of a kind that is not read, or too large a one");
                        }
                    }
                }
            }
            0x4009 => {
                let ink = colour(r.u32()?);
                self.fill(&Trace::far(), &ink, false);
            }
            0x400A | 0x400B => {
                let ink = if kind == 0x400A {
                    let id = r.u32()?;
                    self.named(flags, id)
                } else {
                    Ink::None
                };
                for _ in 0..r.count()? {
                    if self.p.sheet.is_full() {
                        break;
                    }
                    let t = self.boxed(r.area(packed)?);
                    if kind == 0x400A {
                        self.fill(&t, &ink, false);
                    } else {
                        self.line(&t, flags)?;
                    }
                }
            }
            0x400C => {
                let id = r.u32()?;
                let n = r.count()?;
                let points = r.points(n, flags)?;
                let ink = self.named(flags, id);
                let t = self.figure(&points, true);
                self.fill(&t, &ink, true);
            }
            0x400D => {
                let n = r.count()?;
                let points = r.points(n, flags)?;
                let t = self.figure(&points, flags & 0x2000 != 0);
                self.line(&t, flags)?;
            }
            0x400E => {
                let id = r.u32()?;
                let ink = self.named(flags, id);
                let t = self.round(r.area(packed)?, 0.0, 360.0, 1);
                self.fill(&t, &ink, false);
            }
            0x400F => {
                let t = self.round(r.area(packed)?, 0.0, 360.0, 1);
                self.line(&t, flags)?;
            }
            0x4010 => {
                let id = r.u32()?;
                let (from, sweep) = (r.f32()?, r.f32()?);
                let ink = self.named(flags, id);
                let t = self.round(r.area(packed)?, from, sweep, 2);
                self.fill(&t, &ink, false);
            }
            0x4011 | 0x4012 => {
                let (from, sweep) = (r.f32()?, r.f32()?);
                let how = if kind == 0x4011 { 2 } else { 0 };
                let t = self.round(r.area(packed)?, from, sweep, how);
                self.line(&t, flags)?;
            }
            0x4013 => {
                let id = r.u32()?;
                let object = self.object(flags & 0xFF)?;
                let Object::Region(region) = &*object else {
                    return None;
                };
                let ink = self.named(flags, id);
                let before = self.p.state.clone();
                self.cut(region, 1);
                self.fill(&Trace::far(), &ink, false);
                self.p.state = before;
            }
            0x4014 | 0x4015 => {
                let id = r.u32()?;
                let object = self.object(flags & 0xFF)?;
                let Object::Path(path) = &*object else {
                    return None;
                };
                let t = path.trace(&self.matrix());
                if kind == 0x4014 {
                    let ink = self.named(flags, id);
                    self.fill(&t, &ink, true);
                } else {
                    self.line(&t, id)?;
                }
            }
            0x4016 => {
                let id = r.u32()?;
                let tension = r.f32()?;
                let n = r.count()?;
                let points = r.points(n, flags)?;
                let ink = self.named(flags, id);
                let t = self.curves(&soft(&points, tension, true), true);
                self.fill(&t, &ink, flags & 0x2000 == 0);
            }
            0x4017 | 0x4018 => {
                let tension = r.f32()?;
                let some = if kind == 0x4018 {
                    Some((r.u32()? as usize, r.u32()? as usize))
                } else {
                    None
                };
                let n = r.count()?;
                let points = r.points(n, flags)?;
                let mut curve = soft(&points, tension, kind == 0x4017);
                if let Some((from, parts)) = some {
                    let from = from.saturating_mul(3).min(curve.len());
                    curve.drain(..from);
                    curve.truncate(parts.saturating_mul(3).saturating_add(1));
                }
                let t = self.curves(&curve, kind == 0x4017);
                self.line(&t, flags)?;
            }
            0x4019 => {
                let n = r.count()?;
                let points = r.points(n, flags)?;
                let t = self.curves(&points, false);
                self.line(&t, flags)?;
            }
            0x401A | 0x401B => {
                r.at = 8;
                let from = r.area(false)?;
                let own = if kind == 0x401A {
                    let [x, y, w, h] = r.area(packed)?;
                    Matrix([w, 0.0, 0.0, h, x, y])
                } else {
                    let n = r.count()?;
                    let p = r.points(n, flags)?;
                    let [a, b, c] = *p.first_chunk::<3>()?;
                    Matrix([b.0 - a.0, b.1 - a.1, c.0 - a.0, c.1 - a.1, a.0, a.1])
                };
                let id = flags & 0xFF;
                let mut object = self.object(id)?;
                if let Object::Image(Content::Png(d) | Content::Jpeg(d)) = &*object
                    && !whole(d, from)
                {
                    // Its pixels are kept, as more parts of it may follow.
                    let map = decoded(d, &mut self.p.sheet.room);
                    let Some(map) = map else {
                        self.p.sheet.note("very large bitmaps");
                        return None;
                    };
                    self.p.sheet.spend(map.data.len().saturating_mul(4));
                    object = Rc::new(Object::Image(Content::Pixels(map)));
                    self.objects.insert(id, object.clone());
                }
                let Object::Image(content) = &*object else {
                    return None;
                };
                let m = self.matrix().then_inner(own);
                self.p
                    .lay(Cow::Borrowed(content), Some(from), 0xCC_0020, &m, 1.0);
            }
            0x401C => self.text(flags, &mut r)?,
            0x4036 => {
                let id = r.u32()?;
                let options = r.u32()?;
                let turned = r.u32()? != 0;
                let n = r.count()?;
                let glyphs: Option<Vec<u16>> = (0..n).map(|_| r.u16()).collect();
                let text = String::from_utf16_lossy(&glyphs?);
                if options & 1 == 0 {
                    self.p
                        .sheet
                        .note("text that is given by the numbers of its glyphs");
                    return None;
                }
                let one = options & 4 != 0;
                // After an odd number of them some leave a gap.
                let start = r.at;
                let count = if one { 1 } else { n };
                let mut at = r.points(count, 0);
                let sound = |p: &[Point]| {
                    let usual = |v: f64| v == 0.0 || (1.0e-3..1.0e6).contains(&v.abs());
                    p.iter().all(|p| usual(p.0) && usual(p.1))
                };
                if n % 2 == 1 && !at.as_deref().is_some_and(sound) {
                    r.at = start + 2;
                    at = r.points(count, 0);
                }
                let at = at?;
                let first = *at.first()?;
                let object = self.object(flags & 0xFF)?;
                let Object::Font(font) = &*object else {
                    return None;
                };
                let size = self.size_of(font);
                let ink = self.named(flags, id);
                let level = at.iter().all(|p| (p.1 - first.1).abs() < 0.01 * size);
                let places = if one || !level || text.chars().count() != n {
                    Vec::new()
                } else {
                    at.iter().map(|p| p.0 - first.0).collect()
                };
                let before = self.world;
                if turned {
                    let m = r.matrix()?;
                    self.world = self.world.then_inner(m);
                }
                self.words(&text, font, size, first, "start", &ink, places);
                self.world = before;
            }
            0x4025 | 0x4027 | 0x4028 => {
                let into = if kind == 0x4027 {
                    Some((r.area(false)?, r.area(false)?))
                } else {
                    None
                };
                let id = r.u32()?;
                if self.saved.len() < 1000 {
                    self.saved
                        .push((id, self.p.state.clone(), self.world, self.page));
                }
                if let Some(([x, y, w, h], [sx, sy, sw, sh])) = into
                    && sw != 0.0
                    && sh != 0.0
                {
                    let m = Matrix::shift(x, y)
                        .then_inner(Matrix::scale(w / sw, h / sh))
                        .then_inner(Matrix::shift(-sx, -sy));
                    self.world = self.world.then_inner(m);
                }
            }
            0x4026 | 0x4029 => {
                let id = r.u32()?;
                let at = self.saved.iter().rposition(|s| s.0 == id)?;
                let (_, state, world, page) = self.saved.swap_remove(at);
                self.saved.truncate(at);
                (self.p.state, self.world, self.page) = (state, world, page);
            }
            0x402A => self.world = r.matrix()?,
            0x402B => self.world = Matrix::ONE,
            0x402C..=0x402F => {
                let m = match kind {
                    0x402C => r.matrix()?,
                    0x402D => Matrix::shift(r.f32()?, r.f32()?),
                    0x402E => Matrix::scale(r.f32()?, r.f32()?),
                    _ => Matrix::turn(r.f32()?, 0.0, 0.0),
                };
                self.world = if flags & 0x2000 != 0 {
                    m.then_inner(self.world)
                } else {
                    self.world.then_inner(m)
                };
            }
            0x4030 => {
                self.page = (self.unit(flags & 0xFF) * r.f32()?).abs().max(1.0e-9);
            }
            0x4031 => self.p.unclip(),
            0x4032..=0x4034 => {
                let how = match flags >> 8 & 15 {
                    0 => 5,
                    5 => 6,
                    n => n,
                };
                if kind == 0x4032 {
                    self.cut(&Region::Box(r.area(false)?), how);
                    return Some(());
                }
                match (kind, &*self.object(flags & 0xFF)?) {
                    (0x4033, Object::Path(p)) => {
                        let t = p.trace(&self.matrix());
                        self.p.clip(&t, true, how);
                    }
                    (0x4034, Object::Region(g)) => self.cut(g, how),
                    _ => return None,
                }
            }
            0x4004 => self.open = true,
            0x4035 => self.p.sheet.note("a part that is cut out in a rare way"),
            _ => {}
        }
        Some(())
    }
}

impl Reader<'_> {
    fn place(&mut self) -> Option<usize> {
        self.u32().map(|v| v as usize)
    }
}

/// Whether all of a picture is asked for.
fn whole(data: &[u8], [x, y, w, h]: [f64; 4]) -> bool {
    kheru_ooxml::image::sniff(data, u32::MAX, &Default::default()).is_ok_and(|i| {
        x.abs() < 1.0
            && y.abs() < 1.0
            && (w - f64::from(i.width)).abs() < 1.5
            && (h - f64::from(i.height)).abs() < 1.5
    })
}
