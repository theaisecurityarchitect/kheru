//! What a layout puts behind every slide that uses it: its background and
//! its decoration, as pixels, and where in them its logos and words are.

use kheru_ooxml::opc::Package;

use std::time::{Duration, Instant};

use crate::{Limits, slide};

/// How much a colour has to change to count as something to see.
const SEEN: u8 = 16;

/// What something on a layout is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// A picture, a chart or a table.
    Picture,
    /// Words.
    Text,
    /// A small group of shapes, such as a logo.
    Group,
    /// Something that cannot be drawn: its colours are not known.
    Unknown,
}

/// Something on a layout that is there to be seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// What it is.
    pub kind: MarkKind,
    /// Its name in the file.
    pub name: String,
    /// The box around what is seen of it, in pixels.
    left: usize,
    top: usize,
    wide: usize,
    high: usize,
    /// Which pixels of the box it changed, row by row, one bit for each.
    cover: Vec<u64>,
    /// How many those are.
    count: usize,
    /// Pixels per point.
    by: (f64, f64),
}

impl Mark {
    /// What is different between two states of a canvas.
    pub(crate) fn between(
        kind: MarkKind,
        name: &str,
        before: &[u8],
        after: &[u8],
        width: usize,
        by: (f64, f64),
    ) -> Option<Self> {
        let width = width.max(1);
        let differs = |i: usize| {
            let (a, b) = (&before[i * 4..i * 4 + 3], &after[i * 4..i * 4 + 3]);
            a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > SEEN)
        };
        let count = before.len().min(after.len()) / 4;
        let (mut left, mut right, mut top, mut bottom) = (width, 0, usize::MAX, 0);
        for i in (0..count).filter(|i| differs(*i)) {
            let (x, y) = (i % width, i / width);
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
        }
        if right <= left {
            return None;
        }
        let (wide, high) = (right - left, bottom - top);
        let mut cover = vec![0u64; (wide * high).div_ceil(64)];
        let mut count = 0;
        for i in 0..wide * high {
            if differs((top + i / wide) * width + left + i % wide) {
                cover[i / 64] |= 1 << (i % 64);
                count += 1;
            }
        }
        Some(Self {
            kind,
            name: name.chars().take(80).collect(),
            left,
            top,
            wide,
            high,
            count,
            cover,
            by,
        })
    }

    /// Whether it is small enough to be a sign and not a background, on a
    /// slide of this size in points.
    pub fn is_small(&self, width: f64, height: f64) -> bool {
        let (w, h) = (self.wide as f64 / self.by.0, self.high as f64 / self.by.1);
        w <= width * 0.6 && h <= height * 0.6 && w * h <= width * height * 0.12
    }

    /// Whether it is at a pixel.
    fn holds(&self, x: usize, y: usize) -> bool {
        let (Some(x), Some(y)) = (x.checked_sub(self.left), y.checked_sub(self.top)) else {
            return false;
        };
        x < self.wide && y < self.high && self.covers(y * self.wide + x)
    }

    fn covers(&self, i: usize) -> bool {
        self.cover[i / 64] >> (i % 64) & 1 == 1
    }

    /// How many pixels the box around it has.
    pub fn pixels(&self) -> usize {
        self.wide * self.high
    }

    /// How much of it lies where `inside` says so, for points of the slide:
    /// 0 for nothing, 1 for all of it.
    pub fn share(&self, inside: impl Fn(f64, f64) -> bool) -> f64 {
        let hit = (0..self.pixels())
            .filter(|i| {
                self.covers(*i)
                    && inside(
                        ((self.left + i % self.wide) as f64 + 0.5) / self.by.0,
                        ((self.top + i / self.wide) as f64 + 0.5) / self.by.1,
                    )
            })
            .count();
        hit as f64 / self.count.max(1) as f64
    }

    /// The box around it in points: left, top, right, bottom.
    pub fn bounds(&self) -> [f64; 4] {
        [
            self.left as f64 / self.by.0,
            self.top as f64 / self.by.1,
            (self.left + self.wide) as f64 / self.by.0,
            (self.top + self.high) as f64 / self.by.1,
        ]
    }
}

/// What lies behind the slides of a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Behind {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    by: (f64, f64),
    /// What is there to be seen, back to front.
    pub marks: Vec<Mark>,
}

impl Behind {
    /// The colour at a point of the slide, in points; none if the point is
    /// beside the slide or what is there cannot be drawn.
    pub fn at(&self, x: f64, y: f64) -> Option<[u8; 3]> {
        let (x, y) = (x * self.by.0, y * self.by.1);
        if !(x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64) {
            return None;
        }
        let (x, y) = (x as usize, y as usize);
        if self
            .marks
            .iter()
            .any(|m| m.kind == MarkKind::Unknown && m.holds(x, y))
        {
            return None;
        }
        let p = self.pixels.get((y * self.width + x) * 4..)?;
        Some([*p.first()?, *p.get(1)?, *p.get(2)?])
    }
}

impl Behind {
    /// How much memory it takes, about.
    pub fn bytes(&self) -> usize {
        let marks = self.marks.iter().map(|m| m.cover.len() * 8 + 200);
        self.pixels.len() + marks.sum::<usize>()
    }
}

/// The layouts of a file, to be looked at one after the other.
pub struct Layouts<'a>(slide::Deck<'a>);

impl<'a> Layouts<'a> {
    /// Of a presentation or a template.
    pub fn new(package: &'a Package, limits: &'a Limits) -> Result<Self, String> {
        slide::Deck::new(package, limits).map(Self)
    }

    /// What the layout in this part puts behind its slides, on its own
    /// background or on a colour instead: up to `width` pixels wide and
    /// twice as high, drawn within `time`. `map` is an element with other
    /// meanings for the colours, as a slide may have it.
    pub fn behind(
        &self,
        part: &str,
        color: Option<[u8; 3]>,
        map: Option<&kheru_ooxml::Element>,
        width: usize,
        time: Duration,
    ) -> Result<Behind, String> {
        self.0.deadline.set(Instant::now() + time);
        // A tall slide is drawn narrower, so that its height has a limit.
        let (w, h) = self.0.size;
        let width = (width as f64).min(2.0 * width as f64 * w / h) as usize;
        let (page, marks) = slide::Page::behind(&self.0, part, color, map, width.clamp(16, 2000))?;
        if page.canvas.late() {
            return Err("drawing took too long".into());
        }
        Ok(Behind {
            width: page.canvas.width,
            height: page.canvas.height,
            by: (page.zoom.0[0], page.zoom.0[3]),
            pixels: page.canvas.data,
            marks,
        })
    }
}
