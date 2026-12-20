//! Draws the slides of a presentation as pictures.
//!
//! It reads the finished file, not the JSON it may have come from, so it
//! also shows templates and presentations other programs made. The pictures
//! are for looking a deck over: they come close to what PowerPoint shows,
//! and where they do not, they say so in [`Picture::notes`].
//!
//! Files are hostile input: everything that is read and drawn is limited.

mod behind;
mod canvas;
mod chart;
mod custom;
mod figures;
mod fonts;
mod ink;
mod jpeg;
mod math;
mod metafile;
mod number;
mod pixels;
mod preset;
mod raster;
mod slide;
mod solid;
mod style;
mod svg;
mod tables;
mod text;
mod warp;

use std::time::Duration;

use kheru_ooxml::Package;

pub use behind::{Behind, Layouts, Mark, MarkKind};
pub use fonts::{FontBook, FontNeeds, font_names, font_needs};
pub use jpeg::upright;

/// The colours of a part of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shade {
    /// The mean of what is darker than the middle.
    pub dark: [u8; 3],
    /// The mean of what is lighter.
    pub light: [u8; 3],
    /// How much is lighter, in percent.
    pub lighter: u8,
}

/// The most pixels of a picture whose colours are looked at.
const MAX_LOOKED_AT: u64 = 40_000_000;

/// The colours of a picture in a raster of so many parts across and down; on
/// white where it lets something through. Each part has two: that of what is
/// darker and that of what is lighter than its middle, and how much that is. Nothing for an SVG, for a picture that
/// cannot be read and for a very large one.
pub fn colors(
    data: &[u8],
    info: &kheru_ooxml::image::Info,
    across: usize,
    down: usize,
) -> Option<Vec<Shade>> {
    if u64::from(info.width) * u64::from(info.height) > MAX_LOOKED_AT {
        return None;
    }
    pixels::Pixels::read(data, info).ok()?.parts(across, down)
}

/// The mean colour of what a picture shows; what it lets through does not
/// count. Nothing where [`colors`] has nothing, and for an empty picture.
pub fn mean(data: &[u8], info: &kheru_ooxml::image::Info) -> Option<[u8; 3]> {
    if u64::from(info.width) * u64::from(info.height) > MAX_LOOKED_AT {
        return None;
    }
    pixels::Pixels::read(data, info).ok()?.mean()
}

/// An SVG drawn as a bitmap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// The bitmap as a PNG file. What the drawing does not cover is clear.
    pub png: Vec<u8>,
    /// What in it is missing or does not look as it should, in a few words
    /// each.
    pub notes: Vec<&'static str>,
}

/// What PowerPoint itself leaves out of an SVG that was checked before, or
/// shows otherwise than a browser, in a few words each.
pub fn svg_lacks(data: &[u8], limits: &kheru_ooxml::Limits, time: Duration) -> Vec<&'static str> {
    let end = std::time::Instant::now().checked_add(time);
    svg::lacks(data, limits, end).unwrap_or_default()
}

/// The longest side of a bitmap that is drawn from an SVG.
const MAX_BITMAP: usize = 8000;

/// Draws an SVG as a bitmap whose longer side has `side` pixels, at most
/// 8000. It is checked first ([`kheru_ooxml::svg::check`]), and drawing ends
/// when the time is over; then nothing comes of it.
pub fn draw_svg(
    data: &[u8],
    side: usize,
    max_side: u32,
    limits: &kheru_ooxml::Limits,
    time: Duration,
) -> Result<Bitmap, String> {
    let end = std::time::Instant::now().checked_add(time);
    let drawn = svg::draw(data, side.clamp(1, MAX_BITMAP), max_side, limits, end)?;
    if end.is_some_and(|e| std::time::Instant::now() >= e) {
        return Err("drawing took too long".into());
    }
    Ok(Bitmap {
        png: drawn.pixels.png()?,
        notes: drawn.notes,
    })
}

/// Turns a metafile of Windows (EMF, EMF+ or WMF) into an SVG, and says what
/// is missing in it. When the time is over, the rest is left out.
pub fn metafile_svg(data: &[u8], time: Duration) -> Result<(String, Vec<&'static str>), String> {
    let end = std::time::Instant::now().checked_add(time);
    let drawing = metafile::to_svg(data, end)?;
    Ok((drawing.svg, drawing.notes))
}

/// Turns lines drawn by hand (InkML) into an SVG.
pub fn ink_svg(data: &[u8], limits: &kheru_ooxml::Limits) -> Result<String, String> {
    let root = kheru_ooxml::xml::parse(data, limits).map_err(|e| e.to_string())?;
    Ok(ink::read(&root)?.svg)
}

/// The most pixels of all pictures together that letters of a file are filled
/// with, as far as they are looked at.
pub const MAX_LETTER_PIXELS: u64 = 16_000_000;

/// Gives letters that are filled with a picture one colour instead, which
/// `color` finds by the id of the picture, in this element and all below it.
pub fn plain_letters(
    el: &mut kheru_ooxml::Element,
    color: &mut dyn FnMut(&str) -> Option<[u8; 3]>,
) {
    use kheru_ooxml::ns;
    use kheru_ooxml::xml::{Attr, Element, Node};
    let mut todo = vec![el];
    while let Some(el) = todo.pop() {
        if matches!(el.local(), "defRPr" | "rPr")
            && let Some(fill) = el.child_mut(ns::A, "blipFill")
        {
            let id = fill
                .child(ns::A, "blip")
                .and_then(|b| b.attr_ns(ns::R, "embed"));
            if let Some([r, g, b]) = id.and_then(&mut *color) {
                let mut plain = Element::new("srgbClr", ns::A);
                plain.attrs.push(Attr {
                    name: "val".to_owned(),
                    ns: None,
                    value: format!("{r:02X}{g:02X}{b:02X}"),
                });
                *fill = Element::new("solidFill", ns::A);
                fill.children.push(Node::Element(plain));
            }
        }
        todo.extend(el.elements_mut());
    }
}

/// A number in a format such as `#,##0.0`, with the signs of a language.
pub fn number_text(value: f64, format: &str, lang: &str) -> String {
    number::show(value, format, number::Signs::of(lang))
}

/// Whether a label of that size has room within a slice of a pie: somewhere
/// between its middle and its edge. The slice has its middle at the angle
/// `mid` and is `swing` wide, both in degrees; angles run with the clock from
/// the right.
pub fn slice_holds(full: f64, mid: f64, swing: f64, wide: f64, tall: f64) -> bool {
    let (sin, cos) = mid.to_radians().sin_cos();
    (7..=19).rev().any(|n| {
        let r = full * f64::from(n) * 0.05;
        [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)]
            .iter()
            .all(|(a, b)| {
                let (x, y) = (r * cos + a * wide, r * sin + b * tall);
                let off = (y.atan2(x).to_degrees() - mid).rem_euclid(360.0);
                x.hypot(y) <= full && (swing >= 360.0 || off.min(360.0 - off) <= swing / 2.0)
            })
    })
}

/// The most pixels of a sheet.
const MAX_SHEET: usize = 180_000_000;

/// What is drawn at most.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Limits for reading the file.
    pub package: kheru_ooxml::Limits,
    /// The widest picture, in pixels.
    pub max_width: usize,
    /// The most pixels of one picture.
    pub max_pixels: usize,
    /// The most slides drawn in one go.
    pub max_slides: usize,
    /// The most shapes of a slide, with those of its layout and master.
    pub max_shapes: usize,
    /// The longest side of a picture in the file, in pixels.
    pub max_side: u32,
    /// The most pixels of pictures of the file that are kept in memory.
    pub max_pixels_kept: u64,
    /// How long drawing may take altogether.
    pub max_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            package: kheru_ooxml::Limits::default(),
            max_width: 8000,
            max_pixels: 40_000_000,
            max_slides: 500,
            max_shapes: 20_000,
            max_side: 20_000,
            max_pixels_kept: 64_000_000,
            max_time: Duration::from_secs(120),
        }
    }
}

/// What to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The width of a slide in pixels; its height follows.
    pub width: usize,
    /// Which slides, counted from 1; all of them if empty.
    pub slides: Vec<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            width: 1600,
            slides: Vec::new(),
        }
    }
}

/// A piece of an outline for [`outline_cover`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    /// Starts a new figure at a point.
    Move(f64, f64),
    /// A straight line to a point.
    Line(f64, f64),
    /// A curve: two control points and the end.
    Cubic([f64; 6]),
    /// Back to the start of the figure.
    Close,
}

/// How much of each pixel of a square an outline covers, row by row: 0 for
/// nothing, 255 for all of it. The outline is drawn in a square whose sides
/// are `units` long, with round lines of the width `line`, or filled if
/// there is none.
pub fn outline_cover(pieces: &[Piece], units: f64, line: Option<f64>, side: usize) -> Vec<u8> {
    use canvas::{Canvas, Matrix, Outline, Pen, Step};
    use zeno::{Cap, Join};
    let side = side.clamp(1, 4096);
    let mut out = vec![0; side * side];
    let outline = Outline(
        pieces
            .iter()
            .map(|p| match *p {
                Piece::Move(x, y) => Step::Move(x, y),
                Piece::Line(x, y) => Step::Line(x, y),
                Piece::Cubic([a, b, c, d, x, y]) => Step::Cubic(a, b, c, d, x, y),
                Piece::Close => Step::Close,
            })
            .collect(),
    );
    let by = side as f64 / units.max(1.0e-6);
    let pen = line.map(|width| Pen {
        width,
        dash: Vec::new(),
        cap: Cap::Round,
        join: Join::Round,
        ..Pen::default()
    });
    // Only its size counts: a cover is measured against a canvas.
    let canvas = Canvas::new(side, side);
    let Some(cover) = canvas.cover(&outline, &Matrix::scale(by, by), pen.as_ref()) else {
        return out;
    };
    for (y, row) in cover.alpha.chunks_exact(cover.width.max(1)).enumerate() {
        for (x, a) in row.iter().enumerate() {
            let (x, y) = (cover.left + x as i64, cover.top + y as i64);
            if (0..side as i64).contains(&x) && (0..side as i64).contains(&y) {
                out[y as usize * side + x as usize] = *a;
            }
        }
    }
    out
}

/// A slide as a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The number of the slide, counted from 1.
    pub number: usize,
    /// The width in pixels.
    pub width: usize,
    /// The height in pixels.
    pub height: usize,
    /// The pixels, row by row: red, green, blue and 255.
    pub pixels: Vec<u8>,
    /// What does not look as it does in PowerPoint, a sentence each.
    pub notes: Vec<String>,
}

impl Picture {
    /// The picture as a PNG file.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        pixels::to_png(self.width, self.height, &self.pixels)
    }
}

/// Reads the package in the time there is for drawing.
fn open(pptx: &[u8], limits: &Limits) -> Result<Package, String> {
    let timed = kheru_ooxml::Limits {
        deadline: limits
            .package
            .deadline
            .or_else(|| std::time::Instant::now().checked_add(limits.max_time)),
        ..limits.package.clone()
    };
    Package::read(pptx, &timed).map_err(|e| e.to_string())
}

/// How many slides a presentation has.
pub fn count(pptx: &[u8], limits: &Limits) -> Result<usize, String> {
    let package = open(pptx, limits)?;
    Ok(slide::Deck::new(&package, limits)?.slides.len())
}

/// The attribute that marks a run of text for [`gaps`]: its number.
pub const GAP: &str = slide::GAP;

/// Where the marked runs of a slide stand: the middle of each on its
/// baseline, in points. Marked is a run whose properties have the attribute
/// [`GAP`]. What is not drawn, such as hidden shapes, is not there.
pub fn gaps(
    package: &Package,
    part: &str,
    limits: &Limits,
) -> Result<std::collections::BTreeMap<u32, (f64, f64)>, String> {
    // The picture is of no interest, so it is a small one.
    const WIDTH: usize = 64;
    let mut deck = slide::Deck::new(package, limits)?;
    let index = deck
        .slides
        .iter()
        .position(|s| s == part)
        .ok_or("there is no such slide")?;
    deck.gaps = Some(Default::default());
    slide::Page::draw(&deck, index, WIDTH)?;
    let scale = WIDTH as f64 / deck.size.0;
    Ok(deck
        .gaps
        .take()
        .unwrap_or_default()
        .into_inner()
        .into_iter()
        .map(|(n, (x, y))| (n, (x / scale, y / scale)))
        .collect())
}

/// Draws slides, one after the other, and hands each over as soon as it is
/// ready: a long presentation never lies in memory as a whole. What `each`
/// gives back as an error ends it.
pub fn draw_each(
    pptx: &[u8],
    options: &Options,
    limits: &Limits,
    mut each: impl FnMut(Picture) -> Result<(), String>,
) -> Result<(), String> {
    let package = open(pptx, limits)?;
    let deck = slide::Deck::new(&package, limits)?;
    let all: Vec<usize> = if options.slides.is_empty() {
        (1..=deck.slides.len()).collect()
    } else {
        options.slides.clone()
    };
    if all.len() > limits.max_slides {
        return Err(format!(
            "at most {} slides are drawn in one go",
            limits.max_slides
        ));
    }
    let (w, h) = deck.size;
    let height = (options.width as f64 * h / w).round() as usize;
    if options.width < 16
        || options.width > limits.max_width
        || height == 0
        || options.width.saturating_mul(height) > limits.max_pixels
    {
        return Err(format!(
            "a picture is 16 to {} pixels wide and has at most {} pixels",
            limits.max_width, limits.max_pixels
        ));
    }
    if let Some(number) = all.iter().find(|n| **n == 0 || **n > deck.slides.len()) {
        return Err(format!(
            "there is no slide {number}; the presentation has {}",
            deck.slides.len()
        ));
    }
    for number in all {
        if deck.late() {
            return Err(format!(
                "drawing took too long and ended before slide {number}"
            ));
        }
        let page = slide::Page::draw(&deck, number - 1, options.width)
            .map_err(|e| format!("slide {number}: {e}"))?;
        let notes = page.look.notes.take().into_iter().collect();
        each(Picture {
            number,
            width: page.canvas.width,
            height: page.canvas.height,
            pixels: page.canvas.data,
            notes,
        })?;
    }
    Ok(())
}

/// Draws slides and gives them back together.
pub fn draw(pptx: &[u8], options: &Options, limits: &Limits) -> Result<Vec<Picture>, String> {
    let mut out = Vec::new();
    let mut pixels = 0usize;
    draw_each(pptx, options, limits, |p| {
        pixels += p.width * p.height;
        if pixels > limits.max_pixels.saturating_mul(4) {
            return Err("the pictures are too large together; draw fewer at once".into());
        }
        out.push(p);
        Ok(())
    })?;
    Ok(out)
}

/// Puts pictures of slides side by side on one, `columns` in a row.
pub fn sheet(pictures: &[Picture], columns: usize) -> Option<Picture> {
    let mut out = Sheet::new(pictures.len(), columns);
    for p in pictures {
        out.add(p).ok()?;
    }
    out.done()
}

/// One picture that takes the pictures of slides one after the other, so
/// that they need not lie in memory all at once.
#[derive(Debug, Clone)]
pub struct Sheet {
    count: usize,
    columns: usize,
    added: usize,
    /// The size of one slide, as the first one has it.
    slide: (usize, usize),
    whole: Option<Picture>,
}

impl Sheet {
    /// A sheet for so many slides, `columns` in a row.
    pub fn new(count: usize, columns: usize) -> Self {
        Self {
            count,
            columns: columns.clamp(1, count.max(1)),
            added: 0,
            slide: (0, 0),
            whole: None,
        }
    }

    /// Puts the next slide on it.
    pub fn add(&mut self, p: &Picture) -> Result<(), String> {
        if self.added >= self.count {
            return Err("the sheet is full".into());
        }
        if self.whole.is_none() {
            self.slide = (p.width, p.height);
        }
        let (w, h) = self.slide;
        let gap = (w / 40).max(4);
        let whole = match &mut self.whole {
            Some(s) => s,
            empty => {
                let width = self.columns * (w + gap) + gap;
                let height = self.count.div_ceil(self.columns) * (h + gap) + gap;
                if width.saturating_mul(height) > MAX_SHEET {
                    return Err("the sheet is too large; draw fewer slides or smaller ones".into());
                }
                empty.insert(Picture {
                    number: p.number,
                    width,
                    height,
                    pixels: [120, 124, 130, 255].repeat(width * height),
                    notes: Vec::new(),
                })
            }
        };
        let (x, y) = (
            gap + self.added % self.columns * (w + gap),
            gap + self.added / self.columns * (h + gap),
        );
        let wide = p.width.min(w) * 4;
        for (r, row) in p
            .pixels
            .chunks_exact((p.width * 4).max(1))
            .take(h)
            .enumerate()
        {
            let at = ((y + r) * whole.width + x) * 4;
            whole.pixels[at..at + wide].copy_from_slice(&row[..wide]);
        }
        self.added += 1;
        Ok(())
    }

    /// The finished sheet; nothing, if no slide was put on it.
    pub fn done(self) -> Option<Picture> {
        self.whole
    }
}

/// The height of a line of a font and how far its baseline is below the top
/// of it, in sizes of the text.
pub fn line_of(font: &str) -> (f64, f64) {
    let face = text::Face::of(font);
    (face.line, face.ascent)
}

/// The points a preset shape of a size is drawn through, one after the
/// other: its corners, and of every curve its middle and its end. `adjust`
/// holds its handles as a file names them. Nothing for what is not known.
pub fn corners(preset: &str, adjust: &[(String, f64)], w: f64, h: f64) -> Vec<(f64, f64)> {
    let frame = preset::Frame { w, h, adjust };
    let mut out = Vec::new();
    let mut last = (0.0, 0.0);
    for part in preset::parts(preset, &frame).unwrap_or_default() {
        for step in &part.outline.0 {
            let end = match *step {
                canvas::Step::Move(x, y) | canvas::Step::Line(x, y) => (x, y),
                canvas::Step::Quad(a, b, x, y) => {
                    let mid = |p: f64, q: f64, r: f64| (p + 2.0 * q + r) / 4.0;
                    out.push((mid(last.0, a, x), mid(last.1, b, y)));
                    (x, y)
                }
                canvas::Step::Cubic(a, b, c, d, x, y) => {
                    let mid = |p: f64, q: f64, r: f64, s: f64| (p + 3.0 * q + 3.0 * r + s) / 8.0;
                    out.push((mid(last.0, a, c, x), mid(last.1, b, d, y)));
                    (x, y)
                }
                canvas::Step::Close => continue,
            };
            last = end;
            out.push(end);
        }
    }
    out
}
