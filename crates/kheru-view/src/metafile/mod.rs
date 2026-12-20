//! Metafiles of Windows: EMF and WMF. They hold calls to the drawing
//! functions of Windows, one after the other. Here these become an SVG,
//! which is drawn as any other.

mod dib;
mod emf;
mod play;
mod plus;
mod wmf;

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::rc::Rc;
use std::time::Instant;

use crate::canvas::Matrix;
use dib::Bitmap;

/// The most that is written for one metafile.
const MAX_OUT: usize = 48 << 20;
/// The most pixels of all its bitmaps together.
const MAX_PIXELS: usize = 96_000_000;
/// The most pixels that are read, whether they are shown or not.
const MAX_READ: usize = 96_000_000;
/// The most steps one metafile may take; one is about a byte that is read or
/// written.
const MAX_WORK: usize = 400_000_000;
/// How many steps lie between two looks at the clock.
const LOOK: usize = 200_000;
/// The most that is remembered of what was defined before.
const MAX_KNOWN: usize = 4096;
/// The most records that are read.
const MAX_RECORDS: usize = 2_000_000;

/// Bytes of a file, read by their places.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn some<const N: usize>(self, at: usize) -> Option<[u8; N]> {
        self.0.get(at..at.checked_add(N)?)?.try_into().ok()
    }
    fn u16(self, at: usize) -> Option<u16> {
        self.some(at).map(u16::from_le_bytes)
    }
    fn i16(self, at: usize) -> Option<i16> {
        self.some(at).map(i16::from_le_bytes)
    }
    fn u32(self, at: usize) -> Option<u32> {
        self.some(at).map(u32::from_le_bytes)
    }
    fn i32(self, at: usize) -> Option<i32> {
        self.some(at).map(i32::from_le_bytes)
    }
    fn f32(self, at: usize) -> Option<f64> {
        let v = f64::from(self.some(at).map(f32::from_le_bytes)?);
        v.is_finite().then_some(v)
    }
    /// A number of four bytes as a place in the file.
    fn place(self, at: usize) -> Option<usize> {
        self.u32(at).map(|v| v as usize)
    }
    fn part(self, at: usize, length: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(length)?)
    }
    fn from(self, at: usize) -> Bytes<'a> {
        Bytes(self.0.get(at..).unwrap_or_default())
    }
}

type Rgb = [u8; 3];
type Point = (f64, f64);

/// What an area is filled with.
#[derive(Debug, Clone, PartialEq)]
enum Ink {
    None,
    Plain(Rgb, f64),
    /// Something of the list of definitions.
    Named(usize),
}

/// How a line is drawn. Lengths are those of the sheet.
#[derive(Debug, Clone, PartialEq)]
struct Stroke {
    ink: Ink,
    width: f64,
    dash: Vec<f64>,
    cap: &'static str,
    join: &'static str,
    miter: f64,
}

/// Text in one line.
struct Words<'a> {
    text: &'a str,
    /// Where each character begins; empty if it follows from the font.
    places: Vec<f64>,
    family: &'a str,
    size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    anchor: &'static str,
    color: Rgb,
    opacity: f64,
}

/// The SVG as it grows.
struct Sheet {
    defs: String,
    body: String,
    count: usize,
    pixels: usize,
    notes: Vec<&'static str>,
    /// The typefaces of its text, and the characters in it.
    families: BTreeSet<String>,
    letters: BTreeSet<char>,
    /// The box around all that was drawn.
    reach: Option<[f64; 4]>,
    /// What the group that is open keeps its elements to.
    open: Option<usize>,
    /// Whether something counts on the white of the paper.
    paper: bool,
    /// The steps that were taken, and when the clock is looked at next.
    work: usize,
    look: usize,
    end: Option<Instant>,
    /// Whether the steps or the time are used up.
    over: bool,
    /// How many pixels may still be read.
    room: usize,
    clips: HashMap<(Option<usize>, bool, String), usize>,
    tiles: Vec<Tile>,
    hatches: HashMap<(bool, u32, [u8; 4], [u8; 4]), usize>,
}

/// A bitmap that fills areas and is among the definitions.
struct Tile {
    map: Rc<Bitmap>,
    /// The colours its dark and its light pixels have.
    two: Option<[Rgb; 2]>,
    m: [f64; 6],
    id: usize,
}

/// Writes a number shortly.
fn num(out: &mut String, v: f64) {
    let v = if v.is_finite() {
        v.clamp(-1.0e9, 1.0e9)
    } else {
        0.0
    };
    let v = (v * 1000.0).round() / 1000.0;
    let _ = write!(out, "{}", if v == 0.0 { 0.0 } else { v });
}

fn base64(data: &[u8], out: &mut String) {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() {
                char::from(SIGNS[(n >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
}

fn escaped(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
}

/// An outline in the writing of SVG.
#[derive(Debug, Clone, Default, PartialEq)]
struct Trace {
    d: String,
    /// The last point.
    at: Point,
    start: Point,
    reach: Option<[f64; 4]>,
    /// The sides, if it is nothing but a rectangle that stands upright.
    area: Option<[f64; 4]>,
}

impl Trace {
    /// All of the sheet and more.
    fn far() -> Self {
        Self::upright([-1.0e6, -1.0e6, 1.0e6, 1.0e6])
    }
    /// What nothing lies within.
    fn nothing() -> Self {
        Self::upright([0.0; 4])
    }
    fn upright([l, t, r, b]: [f64; 4]) -> Self {
        let mut out = Self::default();
        out.polygon(&[(l, t), (r, t), (r, b), (l, b)]);
        out
    }
    /// Adds the figures of another one.
    fn join(&mut self, other: &Self) {
        self.d.push_str(&other.d);
        self.at = other.at;
        self.start = other.start;
        self.area = None;
        if let Some([l, t, r, b]) = other.reach {
            self.reach = Some(around(self.reach, (l, t)));
            self.reach = Some(around(self.reach, (r, b)));
        }
    }
    fn put(&mut self, sign: char, points: &[Point]) {
        self.area = None;
        self.d.push(sign);
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                self.d.push(' ');
            }
            num(&mut self.d, p.0);
            self.d.push(' ');
            num(&mut self.d, p.1);
            self.reach = Some(around(self.reach, *p));
            self.at = *p;
        }
    }
    fn move_to(&mut self, p: Point) {
        self.start = p;
        self.put('M', &[p]);
    }
    fn line_to(&mut self, p: Point) {
        self.put('L', &[p]);
    }
    fn cubic_to(&mut self, a: Point, b: Point, p: Point) {
        self.put('C', &[a, b, p]);
    }
    fn close(&mut self) {
        if !self.d.is_empty() {
            self.d.push('Z');
            self.at = self.start;
        }
    }
    fn is_empty(&self) -> bool {
        self.d.is_empty()
    }
    /// A closed figure.
    fn polygon(&mut self, points: &[Point]) {
        let alone = self.is_empty();
        if let Some((first, rest)) = points.split_first() {
            self.move_to(*first);
            for p in rest {
                self.line_to(*p);
            }
            self.close();
        }
        if let [a, b, c, d] = points
            && alone
            && (a.1 == b.1 && b.0 == c.0 && c.1 == d.1 && d.0 == a.0
                || a.0 == b.0 && b.1 == c.1 && c.0 == d.0 && d.1 == a.1)
        {
            self.area = self.reach;
        }
    }
}

fn around(reach: Option<[f64; 4]>, p: Point) -> [f64; 4] {
    let [l, t, r, b] = reach.unwrap_or([p.0, p.1, p.0, p.1]);
    [l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)]
}

impl Sheet {
    fn new(end: Option<Instant>) -> Self {
        Self {
            defs: String::new(),
            body: String::new(),
            count: 0,
            pixels: 0,
            notes: Vec::new(),
            families: BTreeSet::new(),
            letters: BTreeSet::new(),
            reach: None,
            open: None,
            paper: false,
            work: 0,
            look: 0,
            end,
            over: false,
            room: MAX_READ,
            clips: HashMap::new(),
            tiles: Vec::new(),
            hatches: HashMap::new(),
        }
    }

    /// Counts steps. When there were too many, or the time is over, nothing
    /// more is drawn.
    fn spend(&mut self, steps: usize) {
        self.work = self.work.saturating_add(steps);
        if self.work >= self.look {
            self.look = self.work.saturating_add(LOOK);
            self.over |= self.work > MAX_WORK || self.end.is_some_and(|end| Instant::now() >= end);
        }
    }

    /// Reads a bitmap as [`dib::read`] does, as long as there is room.
    fn bitmap(&mut self, head: &[u8], bits: Option<&[u8]>, indexed: bool) -> Option<dib::Content> {
        let before = self.room;
        let found = dib::read(head, bits, indexed, &mut self.room);
        self.spend((before - self.room).saturating_mul(2));
        if found.is_none() {
            self.note("a bitmap of a kind that is not read, or too large a one");
        }
        found
    }

    fn note(&mut self, what: &'static str) {
        if !self.notes.contains(&what) && self.notes.len() < 20 {
            self.notes.push(what);
        }
    }

    fn is_full(&self) -> bool {
        self.over || self.defs.len() + self.body.len() > MAX_OUT
    }

    fn next(&mut self) -> usize {
        self.count += 1;
        self.count
    }

    fn touch(&mut self, reach: Option<[f64; 4]>) {
        if let Some([l, t, r, b]) = reach {
            let one = around(self.reach, (l, t));
            self.reach = Some(around(Some(one), (r, b)));
        }
    }

    fn ink(out: &mut String, what: &str, ink: &Ink) {
        match ink {
            Ink::None => {
                let _ = write!(out, " {what}=\"none\"");
            }
            Ink::Plain([r, g, b], opacity) => {
                let _ = write!(out, " {what}=\"#{r:02x}{g:02x}{b:02x}\"");
                if *opacity < 1.0 {
                    let _ = write!(out, " {what}-opacity=\"");
                    num(out, *opacity);
                    out.push('"');
                }
            }
            Ink::Named(id) => {
                let _ = write!(out, " {what}=\"url(#i{id})\"");
            }
        }
    }

    /// Opens a group for what is kept to the same part, so that the part is
    /// worked out once for all. What is mixed with the ground stands alone.
    /// Gives what the element itself still has to say.
    fn enter(&mut self, clip: Option<usize>, blend: Option<&str>) -> Option<usize> {
        let want = clip.filter(|_| blend.is_none());
        if self.open != want {
            if self.open.is_some() {
                self.body.push_str("</g>");
            }
            if want.is_some() {
                self.body.push_str("<g");
                Self::clipped(&mut self.body, want, None);
                self.body.push('>');
            }
            self.open = want;
        }
        clip.filter(|_| blend.is_some())
    }

    fn clipped(out: &mut String, clip: Option<usize>, blend: Option<&str>) {
        if let Some(id) = clip {
            let _ = write!(out, " clip-path=\"url(#i{id})\"");
        }
        if let Some(b) = blend {
            let _ = write!(out, " style=\"mix-blend-mode:{b}\"");
        }
    }

    fn shape(
        &mut self,
        trace: &Trace,
        (fill, even): (&Ink, bool),
        stroke: Option<&Stroke>,
        clip: Option<usize>,
        blend: Option<&str>,
    ) {
        self.spend(trace.d.len() + 100);
        let stroke = stroke.filter(|s| s.ink != Ink::None);
        if trace.is_empty() || (*fill == Ink::None && stroke.is_none()) || self.is_full() {
            return;
        }
        if clip.is_none() {
            let wide = stroke.map_or(0.0, |s| s.width / 2.0);
            self.touch(
                trace
                    .reach
                    .map(|[l, t, r, b]| [l - wide, t - wide, r + wide, b + wide]),
            );
        }
        let clip = self.enter(clip, blend);
        let out = &mut self.body;
        let _ = write!(out, "<path d=\"{}\"", trace.d);
        Self::ink(out, "fill", fill);
        if even {
            out.push_str(" fill-rule=\"evenodd\"");
        }
        if let Some(s) = stroke {
            Self::ink(out, "stroke", &s.ink);
            out.push_str(" stroke-width=\"");
            num(out, s.width);
            let _ = write!(
                out,
                "\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"",
                s.cap, s.join
            );
            num(out, s.miter.max(1.0));
            out.push('"');
            if !s.dash.is_empty() {
                out.push_str(" stroke-dasharray=\"");
                for d in &s.dash {
                    num(out, d.max(0.0));
                    out.push(' ');
                }
                out.push('"');
            }
        }
        Self::clipped(out, clip, blend);
        out.push_str("/>");
    }

    /// A part of the sheet to which what is drawn is kept, within one that
    /// was there before.
    fn clip(&mut self, trace: &Trace, even: bool, within: Option<usize>) -> usize {
        self.spend(trace.d.len() + 100);
        let key = (trace.d.len() < 200).then(|| (within, even, trace.d.clone()));
        if let Some(id) = key.as_ref().and_then(|k| self.clips.get(k)) {
            return *id;
        }
        let id = self.next();
        if let Some(key) = key.filter(|_| self.clips.len() < MAX_KNOWN) {
            self.clips.insert(key, id);
        }
        let _ = write!(self.defs, "<clipPath id=\"i{id}\"");
        Self::clipped(&mut self.defs, within, None);
        let _ = write!(
            self.defs,
            "><path d=\"{}\"{}/></clipPath>",
            trace.d,
            if even { " clip-rule=\"evenodd\"" } else { "" }
        );
        id
    }

    fn matrix(out: &mut String, name: &str, m: &Matrix) {
        let _ = write!(out, " {name}=\"matrix(");
        for (i, v) in m.0.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            // Scales of fine drawings have many places.
            let v = if v.is_finite() { *v } else { 0.0 };
            let _ = write!(out, "{}", (v * 1.0e9).round() / 1.0e9);
        }
        out.push_str(")\"");
    }

    /// A file as an address within the SVG.
    fn address(out: &mut String, kind: &str, data: &[u8]) {
        let _ = write!(out, " href=\"data:image/{kind};base64,");
        base64(data, out);
        out.push('"');
    }

    /// The bitmap as a PNG file, unless there are too many.
    fn png(&mut self, map: &Bitmap) -> Option<Vec<u8>> {
        self.spend(map.data.len().saturating_mul(4));
        if self.pixels + map.data.len() > MAX_PIXELS || map.data.is_empty() || self.is_full() {
            self.note("very large bitmaps");
            return None;
        }
        self.pixels += map.data.len();
        let dots = map.data.iter().map(|c| {
            let a = u32::from(c[3]);
            let f = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), c[3]]
        });
        crate::pixels::Pixels::from_dots(map.width, map.height, dots.collect(), (1.0, 1.0))
            .png()
            .ok()
    }

    /// A picture in the unit square, as `m` lays it on the sheet.
    fn picture(
        &mut self,
        kind: &str,
        data: &[u8],
        m: &Matrix,
        opacity: f64,
        clip: Option<usize>,
        blend: Option<&str>,
    ) {
        if self.is_full() {
            return;
        }
        if clip.is_none() {
            for p in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                self.reach = Some(around(self.reach, m.apply(p.0, p.1)));
            }
        }
        let clip = self.enter(clip, blend);
        let out = &mut self.body;
        out.push_str("<g");
        Self::clipped(out, clip, blend);
        out.push_str("><image width=\"1\" height=\"1\" preserveAspectRatio=\"none\"");
        if opacity < 1.0 {
            out.push_str(" opacity=\"");
            num(out, opacity);
            out.push('"');
        }
        Self::matrix(out, "transform", m);
        Self::address(out, kind, data);
        out.push_str("/></g>");
    }

    /// A bitmap that fills areas again and again; `m` lays its pixels on the
    /// sheet. `two` are the colours its dark and its light pixels have, if
    /// not their own.
    fn tile(&mut self, map: &Rc<Bitmap>, two: Option<[Rgb; 2]>, m: &Matrix) -> Option<usize> {
        let same = |t: &&Tile| Rc::ptr_eq(&t.map, map) && t.two == two && t.m == m.0;
        if let Some(known) = self.tiles.iter().rev().take(64).find(same) {
            return Some(known.id);
        }
        let id = match two {
            None => self.pattern(map, m)?,
            Some(colors) => {
                if map.data.len() > self.room {
                    self.note("very large bitmaps");
                    return None;
                }
                self.room -= map.data.len();
                let mut map = Bitmap::clone(map);
                for p in &mut map.data {
                    let [r, g, b] = colors[usize::from(p[0] >= 128)];
                    *p = [r, g, b, 255];
                }
                self.pattern(&map, m)?
            }
        };
        if self.tiles.len() < MAX_KNOWN {
            self.tiles.push(Tile {
                map: map.clone(),
                two,
                m: m.0,
                id,
            });
        }
        Some(id)
    }

    /// A ground of 8 by 8 pixels, where `on` says which have the first of two
    /// colours. `kind` names it.
    fn hatch(
        &mut self,
        kind: (bool, u32),
        [fore, back]: [[u8; 4]; 2],
        m: &Matrix,
        on: impl Fn(usize, usize) -> bool,
    ) -> Option<usize> {
        let key = (kind.0, kind.1, fore, back);
        if let Some(id) = self.hatches.get(&key) {
            return Some(*id);
        }
        let dot = |i: usize| if on(i % 8, i / 8) { fore } else { back };
        let map = Bitmap {
            width: 8,
            height: 8,
            data: (0..64).map(dot).collect(),
        };
        let id = self.pattern(&map, m)?;
        if self.hatches.len() < MAX_KNOWN {
            self.hatches.insert(key, id);
        }
        Some(id)
    }

    fn pattern(&mut self, map: &Bitmap, m: &Matrix) -> Option<usize> {
        let (w, h) = (map.width, map.height);
        let data = self.png(map)?;
        let id = self.next();
        let out = &mut self.defs;
        let _ = write!(
            out,
            "<pattern id=\"i{id}\" patternUnits=\"userSpaceOnUse\" width=\"{w}\" height=\"{h}\""
        );
        Self::matrix(out, "patternTransform", m);
        let _ = write!(out, "><image width=\"{w}\" height=\"{h}\"");
        Self::address(out, "png", &data);
        out.push_str("/></pattern>");
        Some(id)
    }

    /// Text that begins at the zero point of `m`.
    fn words(&mut self, words: &Words, m: &Matrix, clip: Option<usize>) {
        self.spend(words.text.len().saturating_mul(4) + 200);
        if self.is_full() || words.text.trim().is_empty() || words.size <= 0.0 {
            return;
        }
        if clip.is_none() {
            let wide = words.text.chars().count() as f64 * words.size * 0.5;
            let back = match words.anchor {
                "end" => wide,
                "middle" => wide / 2.0,
                _ => 0.0,
            };
            for p in [(-back, -words.size), (wide - back, 0.0)] {
                self.reach = Some(around(self.reach, m.apply(p.0, p.1)));
            }
        }
        self.enter(clip, None);
        let out = &mut self.body;
        out.push_str("<text xml:space=\"preserve\"");
        Self::matrix(out, "transform", m);
        if !words.places.is_empty() {
            out.push_str(" x=\"");
            for x in &words.places {
                num(out, *x);
                out.push(' ');
            }
            out.push('"');
        }
        out.push_str(" font-family=\"'");
        let family: String = words
            .family
            .chars()
            .filter(|c| !matches!(c, '\'' | '"' | ',' | ';'))
            .take(100)
            .collect();
        escaped(&family, out);
        if self.families.len() < 500 {
            self.families.insert(family);
        }
        self.letters
            .extend(words.text.chars().filter(|c| *c > '\u{2BF}'));
        out.push_str("'\" font-size=\"");
        num(out, words.size);
        out.push('"');
        Self::ink(out, "fill", &Ink::Plain(words.color, words.opacity));
        for (on, what) in [
            (words.bold, " font-weight=\"bold\""),
            (words.italic, " font-style=\"italic\""),
            (words.anchor == "middle", " text-anchor=\"middle\""),
            (words.anchor == "end", " text-anchor=\"end\""),
        ] {
            if on {
                out.push_str(what);
            }
        }
        match (words.underline, words.strike) {
            (true, true) => out.push_str(" text-decoration=\"underline line-through\""),
            (true, false) => out.push_str(" text-decoration=\"underline\""),
            (false, true) => out.push_str(" text-decoration=\"line-through\""),
            _ => {}
        }
        out.push('>');
        escaped(words.text, out);
        out.push_str("</text>");
    }

    /// The whole SVG: `view` is the part of the sheet that is shown, `size`
    /// how large it is by itself, in points.
    fn done(mut self, view: [f64; 4], size: Point) -> Result<Drawing, String> {
        let [l, t, r, b] = view;
        if !view.iter().all(|v| v.is_finite()) || r - l <= 0.0 || b - t <= 0.0 {
            return Err("it has no size".into());
        }
        if self.is_full() {
            self.note("the end of a very large metafile");
        }
        self.enter(None, None);
        let mut svg = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
        for v in [l, t, r - l, b - t] {
            num(&mut svg, v);
            svg.push(' ');
        }
        svg.push_str("\" preserveAspectRatio=\"none\" width=\"");
        num(&mut svg, size.0.clamp(1.0, 20_000.0));
        svg.push_str("pt\" height=\"");
        num(&mut svg, size.1.clamp(1.0, 20_000.0));
        svg.push_str("pt\"><defs>");
        svg.push_str(&self.defs);
        svg.push_str("</defs>");
        if self.paper {
            let mut page = Trace::default();
            page.polygon(&[(l, t), (r, t), (r, b), (l, b)]);
            let _ = write!(svg, "<path d=\"{}\" fill=\"#ffffff\"/>", page.d);
        }
        svg.push_str(&self.body);
        svg.push_str("</svg>");
        Ok(Drawing {
            svg,
            notes: self.notes,
            families: self.families,
            letters: self.letters,
        })
    }
}

/// A metafile as an SVG.
#[derive(Debug)]
pub struct Drawing {
    pub svg: String,
    /// What is missing in it.
    pub notes: Vec<&'static str>,
    /// The typefaces of its text, and the characters beyond Latin ones.
    pub families: BTreeSet<String>,
    pub letters: BTreeSet<char>,
}

/// Whether a file is an EMF or a WMF.
pub fn is_one(data: &[u8]) -> bool {
    emf::is_one(data) || wmf::is_one(data)
}

/// Turns a metafile into an SVG. What is not read when the time is over is
/// left out, which the notes say.
pub fn to_svg(data: &[u8], end: Option<Instant>) -> Result<Drawing, String> {
    if emf::is_one(data) {
        emf::read(data, end)
    } else if wmf::is_one(data) {
        wmf::read(data, end)
    } else {
        Err("it is no metafile".into())
    }
}

#[cfg(test)]
mod tests;
