//! Draws the slides of a presentation as pictures.
//!
//! It reads the finished file, not the JSON it may have come from, so it
//! also shows templates and presentations other programs made. The pictures
//! are for looking a deck over: they come close to what PowerPoint shows,
//! and where they do not, they say so in [`Picture::notes`].
//!
//! Files are hostile input: everything that is read and drawn is limited.

mod canvas;
mod chart;
mod custom;
mod math;
mod number;
mod pixels;
mod preset;
mod slide;
mod style;
mod text;

use std::time::Duration;

use kheru_ooxml::Package;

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
    /// The most pixels of all pictures in the file that are read.
    pub max_pixels_read: u64,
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
            max_pixels_read: 200_000_000,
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

/// How many slides a presentation has.
pub fn count(pptx: &[u8], limits: &Limits) -> Result<usize, String> {
    let package = Package::read(pptx, &limits.package).map_err(|e| e.to_string())?;
    Ok(slide::Deck::new(&package, limits)?.slides.len())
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
    let package = Package::read(pptx, &limits.package).map_err(|e| e.to_string())?;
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
    for number in all {
        if number == 0 || number > deck.slides.len() {
            return Err(format!(
                "there is no slide {number}; the presentation has {}",
                deck.slides.len()
            ));
        }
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
    let first = pictures.first()?;
    let columns = columns.clamp(1, pictures.len());
    let gap = (first.width / 40).max(4);
    let rows = pictures.len().div_ceil(columns);
    let width = columns * (first.width + gap) + gap;
    let height = rows * (first.height + gap) + gap;
    let mut pixels: Vec<u8> = [120, 124, 130, 255].repeat(width.checked_mul(height)?);
    for (i, p) in pictures.iter().enumerate() {
        let (x, y) = (
            gap + i % columns * (first.width + gap),
            gap + i / columns * (first.height + gap),
        );
        let wide = p.width.min(first.width) * 4;
        for (r, row) in p
            .pixels
            .chunks_exact(p.width * 4)
            .take(first.height)
            .enumerate()
        {
            let at = ((y + r) * width + x) * 4;
            pixels[at..at + wide].copy_from_slice(&row[..wide]);
        }
    }
    Some(Picture {
        number: first.number,
        width,
        height,
        pixels,
        notes: Vec::new(),
    })
}
