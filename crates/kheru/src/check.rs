//! Looks at the laid out slides the way a careful reader would: is anything
//! off the slide, on top of something else, too small or too pale to read?

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use kheru_ooxml::Package;
use kheru_ooxml::color::{Color, ColorBase, Rgb, SchemeColor, contrast};
use kheru_ooxml::drawing::{Fill, Gradient, GradientKind};
use kheru_view::{Behind, Layouts, MarkKind};

use crate::decode::{MAX_PROBLEMS, Problem};
use crate::design::Design;
use crate::model::{Align, VAlign};
use crate::scene::{Rect, SceneSlide, Shape, ShapeKind, Work};
use crate::text::Text;

/// Text below this size in points is hard to read from the back of a room.
pub const MIN_READABLE_PT: f64 = 10.0;
/// The contrast text needs against its background.
pub const MIN_CONTRAST: f64 = 4.5;
/// The contrast large text (from 18 pt, or bold from 14 pt) needs.
pub const MIN_CONTRAST_LARGE: f64 = 3.0;

/// How long the layouts of a template may take to be drawn altogether.
/// What is not drawn by then is checked by the colour of its background.
pub const MAX_DRAWING: Duration = Duration::from_secs(15);
/// How wide they are drawn, in pixels.
const DRAWN_WIDTH: usize = 480;
/// How much memory those that are kept may take, in bytes.
const MAX_KEPT: usize = 64_000_000;
/// The most of them that are remembered.
const MAX_KNOWN: usize = 500;
/// How often it may be asked on one slide whether a shape is at a point, to
/// know more than the colour in the middle of a text.
const MAX_POINTS: usize = 10_000_000;
/// How many pixels of logos and words of a template may be compared with
/// the shapes of one slide.
const MAX_PIXELS: usize = 30_000_000;
/// The part of the area behind a text that may be hard to read on before
/// it is said.
const UNREADABLE: f64 = 0.15;
/// The part of a logo that may be covered before it is said.
const COVERED: f64 = 0.1;

/// How much better another colour has to be for text that stays weak.
const CLEARLY: f64 = 1.5;

/// The part of a layout in the file, and the colour behind it if it is not
/// its own background, and whether light and dark are turned around.
type Key = (String, Option<Rgb>, bool);

/// What a layout draws. Over a ground that is not one colour it is drawn
/// twice, on black and on white: from both follows what shines through.
pub type Back = (Rc<Behind>, Option<Rc<Behind>>);

/// What the layouts of a template put behind its slides, each drawn once.
pub struct Backs<'a> {
    layouts: Option<Layouts<'a>>,
    known: HashMap<Key, Option<Rc<Behind>>>,
    /// The memory they take.
    kept: usize,
    /// How long drawing may still take.
    left: Duration,
    /// Whether there was not enough time for all.
    pub late: bool,
}

impl<'a> Backs<'a> {
    /// Of a template, if there is one.
    pub fn new(template: Option<&'a Package>, limits: &'a kheru_view::Limits) -> Self {
        Self {
            layouts: template.and_then(|p| Layouts::new(p, limits).ok()),
            known: HashMap::new(),
            kept: 0,
            left: limits.max_time,
            late: false,
        }
    }

    /// What is behind this slide; nothing if the design is not a template's
    /// or the layout cannot be drawn.
    pub fn of(&mut self, design: &Design, slide: &SceneSlide) -> Option<Back> {
        let part = design.layouts.get(slide.layout)?.part.clone()?;
        let many = slide.background_picture.is_some()
            || matches!(&slide.background, Some(f) if !matches!(f, Fill::Solid(_) | Fill::None));
        if many {
            let black = self.drawn(design, slide, &part, Some([0; 3]))?;
            let white = self.drawn(design, slide, &part, Some([255; 3]))?;
            return Some((black, Some(white)));
        }
        let color = slide
            .background
            .as_ref()
            .and_then(fill_color)
            .map(|c| design.rgb(&c));
        Some((self.drawn(design, slide, &part, color)?, None))
    }

    fn drawn(
        &mut self,
        design: &Design,
        slide: &SceneSlide,
        part: &str,
        color: Option<Rgb>,
    ) -> Option<Rc<Behind>> {
        let layouts = self.layouts.as_ref()?;
        let key = (part.to_owned(), color, slide.turned);
        if !self.known.contains_key(&key) {
            // Only the time for drawing counts, not that for the checks.
            let begun = Instant::now();
            let drawn = if self.left.is_zero() {
                None
            } else {
                let map = slide.turned.then(|| design.map_element());
                layouts
                    .behind(&key.0, color, map.as_ref(), DRAWN_WIDTH, self.left)
                    .ok()
                    .map(Rc::new)
            };
            self.left = self.left.saturating_sub(begun.elapsed());
            self.late |= drawn.is_none() && self.left.is_zero();
            let size = drawn.as_ref().map_or(0, |b| b.bytes());
            if self.kept + size > MAX_KEPT || self.known.len() >= MAX_KNOWN {
                self.known.clear();
                self.kept = 0;
            }
            self.kept += size;
            self.known.insert(key.clone(), drawn);
        }
        self.known.get(&key)?.clone()
    }
}

fn push(out: &mut Vec<Problem>, path: &str, message: String, hint: &str) {
    // The same finding on every slide, such as a small footer, is said once.
    if out.iter().any(|p| p.path == path && p.message == message) {
        return;
    }
    // One more than is shown, so that `close` knows something was left out.
    if out.len() <= MAX_PROBLEMS {
        out.push(Problem::new(path, message).hint(hint));
    }
}

/// Ends the checks: says so if there was more to report than is shown.
pub fn close(out: &mut Vec<Problem>) {
    if out.len() > MAX_PROBLEMS {
        out.truncate(MAX_PROBLEMS);
        out.push(Problem::new("", "more findings are not shown"));
    }
}

/// Whether the shape shows something a reader is meant to take in.
fn has_content(shape: &Shape) -> bool {
    match &shape.kind {
        ShapeKind::Text(t) => shape.icon || !t.text.is_blank(),
        ShapeKind::Line { .. } | ShapeKind::Group(_) => false,
        _ => true,
    }
}

/// The colour a fill shows, if it is a plain one.
fn fill_color(fill: &Fill) -> Option<Color> {
    match fill {
        Fill::Solid(c) => Some(*c),
        Fill::Gradient(g) => g.stops.first().map(|s| s.1),
        _ => None,
    }
}

/// The colour a fill shows at a point: of a gradient the colour between its
/// stops.
fn color_at(design: &Design, fill: &Fill, frame: &Rect, x: f64, y: f64) -> Option<Color> {
    let Fill::Gradient(Gradient { stops, kind }) = fill else {
        return fill_color(fill);
    };
    let (fx, fy) = (
        (x - frame.x) / frame.w.max(1e-6) - 0.5,
        (y - frame.y) / frame.h.max(1e-6) - 0.5,
    );
    let at = 100_000.0
        * match kind {
            GradientKind::Linear(angle) => {
                let (sin, cos) = (f64::from(*angle) / 60_000.0).to_radians().sin_cos();
                let reach = (sin.abs() + cos.abs()) / 2.0;
                (fx * cos + fy * sin) / reach.max(1e-6) / 2.0 + 0.5
            }
            // A circle that goes through the corners.
            GradientKind::Radial => {
                let away = (fx * frame.w).hypot(fy * frame.h);
                away * 2.0 / frame.w.hypot(frame.h).max(1e-6)
            }
        };
    let next = stops.iter().position(|s| f64::from(s.0) >= at);
    let (a, b) = match next {
        Some(0) => return Some(stops[0].1),
        Some(i) => (&stops[i - 1], &stops[i]),
        None => return stops.last().map(|s| s.1),
    };
    let t = (at - f64::from(a.0)) / f64::from(b.0 - a.0).max(1.0);
    let mix = |a: f64, b: f64| a + (b - a) * t;
    let alpha = |c: &Color| c.alpha.map_or(1.0, |v| f64::from(v) / 100_000.0);
    let (one, two) = (design.rgb(&a.1), design.rgb(&b.1));
    let [r, g, b_] = [0, 1, 2].map(|i| mix(f64::from(one[i]), f64::from(two[i])).round() as u8);
    Some(Color::rgb(r, g, b_).with_alpha(mix(alpha(&a.1), alpha(&b.1))))
}

/// The colour of a shape with this fill at a point of the slide: its fill is
/// mirrored and turned with it.
fn color_of(design: &Design, shape: &Shape, fill: &Fill, x: f64, y: f64) -> Option<Color> {
    let f = &shape.frame;
    let (mut x, mut y) = turned(shape, x, y, -1.0);
    if shape.flip.0 {
        x = f.x + f.right() - x;
    }
    if shape.flip.1 {
        y = f.y + f.bottom() - y;
    }
    let color = color_at(design, fill, f, x, y)?;
    let space = match &shape.kind {
        ShapeKind::Text(t) => t.effects.as_ref().and_then(|e| e.space),
        _ => None,
    };
    let Some(space) = space else {
        return Some(color);
    };
    // Light and material change what is seen.
    let (seen, hides) = space.face(design.rgb(&color).map(f64::from));
    let [r, g, b] = seen.map(|c| c.round() as u8);
    let alpha = f64::from(color.alpha.unwrap_or(100_000)) / 100_000.0;
    Some(Color::rgb(r, g, b).with_alpha(alpha * hides))
}

/// The colours of a picture behind a slide, coarsely.
pub struct Photo {
    colors: Vec<kheru_view::Shade>,
    /// Its width by its height.
    aspect: f64,
}

/// How many colours of a picture are looked at across and down.
const PHOTO: (usize, usize) = (64, 36);

impl Photo {
    /// What cannot be read, such as a drawing or a very large photo, may be
    /// black and white everywhere.
    pub fn of(media: &crate::scene::Media) -> Self {
        let colors =
            kheru_view::colors(&media.data, &media.info, PHOTO.0, PHOTO.1).unwrap_or_else(|| {
                let unknown = kheru_view::Shade {
                    dark: [0; 3],
                    light: [255; 3],
                    lighter: 50,
                };
                vec![unknown; PHOTO.0 * PHOTO.1]
            });
        Self {
            colors,
            aspect: f64::from(media.info.width) / f64::from(media.info.height),
        }
    }

    /// The colours at a place of the slide, which the picture fills.
    fn at(&self, x: f64, y: f64, size: &crate::model::SlideSize) -> Option<&kheru_view::Shade> {
        let (mut u, mut v) = (x / size.width, y / size.height);
        let frame = size.width / size.height;
        if frame > self.aspect {
            v = 0.5 + (v - 0.5) * self.aspect / frame;
        } else {
            u = 0.5 + (u - 0.5) * frame / self.aspect;
        }
        let cell = |t: f64, n: usize| ((t * n as f64).max(0.0) as usize).min(n - 1);
        let i = cell(v, PHOTO.1) * PHOTO.0 + cell(u, PHOTO.0);
        self.colors.get(i)
    }
}

/// The contrast of a text, what it should be, and the row and the column of
/// a table it is in.
type Faint = (f64, f64, Option<(usize, usize)>);

/// A slide and what is behind it.
struct View<'a> {
    design: &'a Design,
    slide: &'a SceneSlide,
    back: Option<&'a Back>,
    photo: Option<&'a Photo>,
    work: Work,
    points: Work,
    pixels: Work,
}

impl View<'_> {
    /// What a shape with text is filled with, by itself or by the template.
    fn fill_of<'s>(&'s self, t: &'s crate::scene::TextShape) -> Option<&'s Fill> {
        t.fill.as_ref().or_else(|| {
            let ph = t.ph?;
            let layout = self.design.layouts.get(self.slide.layout)?;
            let def = layout.placeholders.iter().find(|d| d.ph == ph)?;
            def.fill.as_ref()
        })
    }

    /// What lies behind a point of a shape: the fills below it, painted over
    /// the background of the slide, which is `ground` where there is a picture
    /// behind the slide. `None` when a picture is in the way.
    fn at(&self, below: &[&Shape], (x, y): (f64, f64), ground: Option<Rgb>) -> Option<Rgb> {
        let (design, slide) = (self.design, self.slide);
        let ground = match (&slide.background, ground) {
            (_, Some(ground)) => Some(ground),
            (Some(fill), None) => {
                let all = Rect::new(0.0, 0.0, design.size.width, design.size.height);
                let color = color_at(design, fill, &all, x, y)?;
                Some(design.rgb_over(&color, design.slot(SchemeColor::Bg1)))
            }
            (None, None) => None,
        };
        let mut decor: &[Shape] = &[];
        let mut rgb = match self.back {
            Some((black, Some(white))) => {
                let (black, white) = (black.at(x, y), white.at(x, y));
                black.zip(white).zip(ground).map(|((b, w), ground)| {
                    std::array::from_fn(|i| {
                        let through = u32::from(w[i].saturating_sub(b[i]));
                        (u32::from(b[i]) + u32::from(ground[i]) * through / 255).min(255) as u8
                    })
                })
            }
            Some((back, None)) => back.at(x, y),
            None => {
                if let Some(l) = design.layouts.get(slide.layout)
                    && !slide.bare
                {
                    decor = &l.decor;
                }
                Some(ground.unwrap_or_else(|| design.rgb(&design.background(slide.layout))))
            }
        };
        for shape in decor.iter().chain(below.iter().copied()) {
            if !shape.covers(x, y, &self.work) {
                continue;
            }
            match &shape.kind {
                ShapeKind::Text(t) => match self.fill_of(t) {
                    Some(Fill::None) | None => {}
                    Some(fill) => rgb = self.over(&color_of(design, shape, fill, x, y)?, rgb),
                },
                ShapeKind::Picture(_) => return None,
                _ => {}
            }
        }
        rgb
    }

    /// Whether the colours behind a text differ from place to place.
    fn varied(&self, below: &[&Shape], own: Option<&Fill>, frame: &Rect) -> bool {
        let runs = |f: Option<&Fill>| matches!(f, Some(Fill::Gradient(_)));
        self.back.is_some()
            || self.photo.is_some()
            || runs(self.slide.background.as_ref())
            || runs(own)
            || below.iter().any(|s| {
                let ShapeKind::Text(t) = &s.kind else {
                    return false;
                };
                match self.fill_of(t) {
                    Some(Fill::Gradient(_)) => s.rotate != 0.0 || touch(&s.frame, frame),
                    Some(Fill::Solid(_)) => s.rotate == 0.0 && ends_in(&s.frame, frame),
                    _ => false,
                }
            })
    }

    /// A colour over another. One that lets nothing through hides what is
    /// not known.
    fn over(&self, color: &Color, below: Option<Rgb>) -> Option<Rgb> {
        match below {
            Some(below) => Some(self.design.rgb_over(color, below)),
            None => {
                let (on_black, on_white) = (
                    self.design.rgb_over(color, [0; 3]),
                    self.design.rgb_over(color, [255; 3]),
                );
                (on_black == on_white).then_some(on_black)
            }
        }
    }

    /// The colours behind an area of a shape, and how often each was found:
    /// the one in its middle, or many where they differ.
    fn behind(
        &self,
        below: &[&Shape],
        own: Option<&Fill>,
        area: Rect,
        shape: &Shape,
    ) -> Vec<(Rgb, usize)> {
        const ACROSS: usize = 12;
        const DOWN: usize = 6;
        // Only what is near is looked at for every point.
        let bounds = around(area, shape);
        let varied = self.varied(below, own, &bounds);
        let near: Vec<&Shape> = below
            .iter()
            .copied()
            .filter(|s| s.rotate != 0.0 || !varied || touch(&s.frame, &bounds))
            .collect();
        let many = varied && self.points.take(ACROSS * DOWN * (near.len() + 1));
        let (across, down) = if many { (ACROSS, DOWN) } else { (1, 1) };
        let mut found: BTreeMap<Rgb, usize> = BTreeMap::new();
        for i in 0..across * down {
            let x = area.x + area.w * ((i % across) as f64 + 0.5) / across as f64;
            let y = area.y + area.h * ((i / across) as f64 + 0.5) / down as f64;
            let place = turned(shape, x, y, 1.0);
            let fill = match own {
                Some(Fill::None) | None => None,
                Some(fill) => match color_of(self.design, shape, fill, place.0, place.1) {
                    Some(c) => Some(c),
                    None => continue,
                },
            };
            let mut add = |ground: Option<Rgb>, weight: usize| {
                let mut rgb = self.at(&near, place, ground);
                if let Some(c) = &fill {
                    rgb = self.over(c, rgb);
                }
                if let Some(rgb) = rgb
                    && weight > 0
                {
                    *found.entry(rgb).or_default() += weight;
                }
            };
            match self.photo {
                Some(photo) => {
                    if let Some(c) = photo.at(place.0, place.1, &self.design.size) {
                        let lighter = usize::from(c.lighter.min(100));
                        add(Some(c.dark), 100 - lighter);
                        add(Some(c.light), lighter);
                    }
                }
                None => add(None, 100),
            }
        }
        found.into_iter().collect()
    }
}

/// Whether a shape covers a part of an area and not all of it.
fn ends_in(shape: &Rect, area: &Rect) -> bool {
    let wide = shape.right().min(area.right()) - shape.x.max(area.x);
    let high = shape.bottom().min(area.bottom()) - shape.y.max(area.y);
    wide > 1.0 && high > 1.0 && (wide < area.w - 1.0 || high < area.h - 1.0)
}

/// Whether two frames meet.
fn touch(a: &Rect, b: &Rect) -> bool {
    a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
}

/// A point that is turned with a shape, or back if `way` is -1.
fn turned(shape: &Shape, x: f64, y: f64, way: f64) -> (f64, f64) {
    if shape.rotate == 0.0 {
        return (x, y);
    }
    let f = &shape.frame;
    let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
    let (sin, cos) = (shape.rotate * way).to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
}

/// The box around an area that is turned with a shape.
fn around(area: Rect, shape: &Shape) -> Rect {
    let corners = [
        (area.x, area.y),
        (area.right(), area.y),
        (area.x, area.bottom()),
        (area.right(), area.bottom()),
    ]
    .map(|(x, y)| turned(shape, x, y, 1.0));
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in corners {
        (l, r) = (l.min(x), r.max(x));
        (t, b) = (t.min(y), b.max(y));
    }
    Rect::new(l, t, r - l, b - t)
}

/// Where the words of a text are inside its frame, as far as that can be
/// told without drawing them.
pub(crate) fn words(text: &Text, frame: Rect, design: &Design) -> Rect {
    let [left, top, right, bottom] = text.insets;
    let room = Rect::new(
        frame.x + left,
        frame.y + top,
        (frame.w - left - right).max(1.0),
        (frame.h - top - bottom).max(1.0),
    );
    let size = crate::text::measure(text, room.w, &design.fonts());
    let high = size.height.max(1.0);
    let y = match text.anchor {
        VAlign::Top => room.y,
        VAlign::Middle => room.y + (room.h - high) / 2.0,
        VAlign::Bottom => room.bottom() - high,
    };
    if text.columns > 1 {
        return Rect::new(room.x, y, room.w, high);
    }
    let mut ends: Option<(f64, f64)> = None;
    for para in text.paras.iter().filter(|p| !p.runs.is_empty()) {
        // A list starts at its mark, which hangs to the left, and to the
        // right in text that is read from there.
        let style = &para.style;
        let start = (style.margin + style.indent.min(0.0)).max(0.0);
        let one = Text {
            paras: vec![para.clone()],
            wrap: text.wrap,
            ..Text::empty()
        };
        let inner = crate::text::measure(&one, room.w, &design.fonts()).width + style.margin;
        let wide = if text.wrap { inner.min(room.w) } else { inner };
        let (before, after) = if style.rtl {
            (0.0, start.min(wide))
        } else {
            (start.min(wide), 0.0)
        };
        let (l, r) = match (style.align, style.rtl) {
            (Align::Center, _) => {
                let l = room.x + (room.w - wide) / 2.0;
                (l, l + wide)
            }
            (Align::Right, _) | (Align::Justify, true) => {
                (room.right() - wide + before, room.right() - after)
            }
            _ => (room.x + before, room.x + wide - after),
        };
        ends = Some(ends.map_or((l, r), |(a, b)| (a.min(l), b.max(r))));
    }
    let (l, r) = ends.unwrap_or((room.x, room.right()));
    Rect::new(l, y, (r - l).max(1.0), high)
}

/// The least contrast against the colours behind a text that counts: what
/// is worse on a small part of the area is passed over.
fn least(backs: &[(Rgb, usize)], of: impl Fn(Rgb) -> f64) -> Option<f64> {
    let mut all: Vec<(f64, usize)> = backs.iter().map(|(b, n)| (of(*b), *n)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: usize = all.iter().map(|a| a.1).sum();
    let mut seen = 0;
    all.into_iter()
        .find(|(_, n)| {
            seen += n;
            seen as f64 > total as f64 * UNREADABLE
        })
        .map(|(r, _)| r)
}

/// The sign of the template a shape covers: a logo, or words.
fn covered(view: &View, shape: &Shape) -> Option<String> {
    let back = &view.back?.0;
    let (width, height) = (view.design.size.width, view.design.size.height);
    let f = shape.frame;
    let filled = match &shape.kind {
        ShapeKind::Text(t) => matches!(&t.fill, Some(fill) if *fill != Fill::None) || shape.icon,
        ShapeKind::Line { .. } | ShapeKind::Group(_) => return None,
        _ => true,
    };
    let area = match &shape.kind {
        ShapeKind::Text(t) if !filled => {
            if t.text.is_blank() {
                return None;
            }
            words(&t.text, crate::draw::text_room(&t.geometry, f), view.design)
        }
        _ => f,
    };
    // A panel over the whole slide hides the template on purpose.
    if filled && area.w * area.h > width * height * 0.6 {
        return None;
    }
    let bounds = around(area, shape);
    let mark = back.marks.iter().find(|m| {
        let [l, t, r, b] = m.bounds();
        m.kind != MarkKind::Unknown
            && (m.kind == MarkKind::Text || m.is_small(width, height))
            && touch(&bounds, &Rect::new(l, t, r - l, b - t))
            && view.pixels.take(m.pixels())
            && m.share(|x, y| {
                let (x, y) = turned(shape, x, y, -1.0);
                (area.x..=area.right()).contains(&x)
                    && (area.y..=area.bottom()).contains(&y)
                    && (!filled || shape.covers(x, y, &view.work))
            }) > COVERED
    })?;
    Some(if mark.name.is_empty() {
        "a picture".to_owned()
    } else {
        format!("\"{}\"", mark.name)
    })
}

/// The least contrast of a text in a frame that is too little, and what it
/// should be. `shape` is what the text is in: it may be turned.
fn palest(
    view: &View,
    below: &[&Shape],
    of: (&Text, Option<&Fill>),
    f: Rect,
    shape: &Shape,
) -> Option<(f64, f64)> {
    contrasts(view, below, of, f, shape)?
        .into_iter()
        .filter(|(ratio, need)| is_weak(*ratio, *need))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Whether a contrast is less than it should be.
fn is_weak(ratio: f64, need: f64) -> bool {
    ratio < need - 0.05
}

/// The contrast of each run of a text, and what it should be. Nothing if it
/// is not known what is behind the text.
fn contrasts(
    view: &View,
    below: &[&Shape],
    (text, fill): (&Text, Option<&Fill>),
    f: Rect,
    shape: &Shape,
) -> Option<Vec<(f64, f64)>> {
    let design = view.design;
    let area = if view.varied(below, fill, &around(f, shape)) {
        words(text, f, design)
    } else {
        f
    };
    let backs = view.behind(below, fill, area, shape);
    if backs.is_empty() {
        return None;
    }
    let mut all = Vec::new();
    // The lines of program code lie on marks of their own.
    let by_line = text.paras.iter().any(|p| p.style.exact);
    let fonts = design.fonts();
    let mut top = f.y + text.insets[1];
    for para in &text.paras {
        let mut own_backs = Vec::new();
        if by_line {
            let wide = (f.w - text.insets[0] - text.insets[2]).max(1.0);
            let h = crate::text::paragraph_height(para, wide, &fonts);
            let at = Rect::new(f.x, top, f.w, h);
            top += h;
            own_backs = view.behind(below, fill, at, shape);
        }
        let backs = if own_backs.is_empty() {
            &backs
        } else {
            &own_backs
        };
        for run in &para.runs {
            if run.text.trim().is_empty() {
                all.push((f64::INFINITY, 0.0));
                continue;
            }
            let s = &run.style;
            let against = |back: Rgb| {
                let back = match &s.highlight {
                    Some(h) => design.rgb_over(h, back),
                    None => back,
                };
                let mut ratio = contrast(design.rgb_over(&s.color, back), back);
                if let Some(line) = &s.outline {
                    ratio = ratio.max(contrast(design.rgb_over(line, back), back));
                }
                if let crate::text::RunKind::Math(f) = &run.kind {
                    for c in f.colors() {
                        ratio = ratio.min(contrast(design.rgb_over(&c, back), back));
                    }
                }
                ratio
            };
            let ratio = least(backs, against).unwrap_or(f64::INFINITY);
            let large = s.size >= 18.0 || (s.bold && s.size >= 14.0);
            let need = if large {
                MIN_CONTRAST_LARGE
            } else {
                MIN_CONTRAST
            };
            all.push((ratio, need));
        }
    }
    Some(all)
}

/// Gives text whose colour is that of its layout another one, where the
/// author changed what is behind it and it can no longer be read.
pub fn lift(
    design: &Design,
    slide: &mut SceneSlide,
    (back, photo): (Option<&Back>, Option<&Photo>),
) {
    if !slide.turned && slide.background.is_none() && slide.background_picture.is_none() {
        return;
    }
    let mut better: Vec<(usize, Text)> = Vec::new();
    {
        let view = View {
            design,
            slide,
            back,
            photo,
            work: Work::new(),
            points: Work::of(MAX_POINTS),
            pixels: Work::of(MAX_PIXELS),
        };
        let mut below: Vec<&Shape> = Vec::new();
        for (i, shape) in slide.shapes.iter().enumerate() {
            if let ShapeKind::Text(t) = &shape.kind
                && t.ph.is_some()
                && !shape.unseen
            {
                let fill = view.fill_of(t);
                let seen = |text: &Text| contrasts(&view, &below, (text, fill), shape.frame, shape);
                let Some(now) = seen(&t.text) else {
                    crate::scene::flat(std::slice::from_ref(shape), &mut below);
                    continue;
                };
                let mut found = None;
                if now
                    .iter()
                    .any(|(ratio, need)| is_weak(*ratio, *need) || slide.turned)
                {
                    // Each run by itself: one may be marked, another have a
                    // colour of its own.
                    let [ink, paper] = [SchemeColor::Tx1, SchemeColor::Bg1].map(Color::scheme);
                    let soft = crate::design::muted();
                    let slots = [ink, paper, soft];
                    let others = slots.map(|color| {
                        let mut other = t.text.clone();
                        let runs = other.paras.iter_mut().flat_map(|p| &mut p.runs);
                        runs.for_each(|run| run.style.color = color);
                        seen(&other).unwrap_or_default()
                    });
                    let mut text = t.text.clone();
                    let runs = text.paras.iter_mut().flat_map(|p| &mut p.runs);
                    for (i, run) in runs.enumerate() {
                        let (ratio, need) = now[i];
                        // A fixed grey was made for the other ground.
                        let fixed = matches!(run.style.color.base, ColorBase::Rgb([r, g, b])
                            if r.max(g).max(b) - r.min(g).min(b) < 40);
                        let need = if slide.turned && fixed {
                            MIN_CONTRAST
                        } else {
                            need
                        };
                        if run.style.chosen || !is_weak(ratio, need) {
                            continue;
                        }
                        // What was softer than the text of its layout is so
                        // on the other ground as well.
                        let (was_paper, was_ink) = (design.rgb(&ink), design.rgb(&paper));
                        let was_soft = slide.turned
                            && fixed
                            && contrast(design.rgb(&run.style.color), was_paper) * 2.0
                                < contrast(was_ink, was_paper);
                        if was_soft
                            && let Some((r, _)) = others[2].get(i)
                            && !is_weak(*r, need)
                        {
                            run.style.color = soft;
                            continue;
                        }
                        let better = slots[..2]
                            .iter()
                            .zip(&others)
                            .filter_map(|(color, all)| Some((color, all.get(i)?.0)))
                            .max_by(|a, b| a.1.total_cmp(&b.1))
                            .filter(|(_, r)| !is_weak(*r, need) || *r >= ratio * CLEARLY);
                        if let Some((color, _)) = better {
                            run.style.color = *color;
                        }
                    }
                    found = (text != t.text).then_some(text);
                }
                better.extend(found.map(|text| (i, text)));
            }
            crate::scene::flat(std::slice::from_ref(shape), &mut below);
        }
    }
    for (i, text) in better {
        crate::inline::follow(&text, &mut slide.shapes[i + 1..]);
        if let ShapeKind::Text(t) = &mut slide.shapes[i].kind {
            t.text = text;
        }
    }
}

/// A see-through text of the author's that lets at least this much through
/// is meant to, such as a watermark.
const FAINT_ON_PURPOSE: u32 = 50_000;

/// The colour a see-through text has on what is behind it. `None` if it
/// stays as it is: it is not see-through, or the author wants what lies
/// behind it to be seen.
fn solid(design: &Design, color: Color, chosen: bool, backs: &[(Rgb, usize)]) -> Option<Color> {
    let alpha = color.alpha.filter(|a| *a < 100_000)?;
    if chosen && alpha <= FAINT_ON_PURPOSE {
        return None;
    }
    let opaque = Color {
        alpha: None,
        ..color
    };
    let total: usize = backs.iter().map(|b| b.1).sum();
    if total == 0 {
        // It is not known what is there: only the full colour is safe.
        return (!chosen).then_some(opaque);
    }
    let [r, g, b] = if let [(only, _)] = backs {
        design.rgb_over(&color, *only)
    } else {
        // Of many colours the usual one, if most of them are alike.
        if chosen && !backs.iter().any(|b| b.1 as f64 >= total as f64 * 0.8) {
            return None;
        }
        let mean = [0, 1, 2].map(|i| {
            let sum: f64 = backs.iter().map(|b| f64::from(b.0[i]) * b.1 as f64).sum();
            (sum / total as f64).round() as u8
        });
        design.rgb_over(&color, mean)
    };
    let mixed = Color::rgb(r, g, b);
    let reads = |c: &Color| {
        least(backs, |back| contrast(design.rgb_over(c, back), back)).unwrap_or(f64::INFINITY)
    };
    // Mixed for the middle of what is there it may be lost at its ends.
    if !chosen && reads(&mixed) < MIN_CONTRAST.min(reads(&color)) {
        return Some(opaque);
    }
    Some(mixed)
}

/// What a text becomes when its colours are made solid.
enum Settled {
    Text(Text),
    Cells(Vec<(usize, usize, Text)>),
    Chart(Color),
}

/// Gives see-through text the solid colour it is seen in. LibreOffice cuts
/// off the lower part of see-through letters, and a grey is a grey.
///
/// `usual` is the design the layouts of the file are written with; the
/// slide may have its colours turned around.
pub fn settle(
    design: &Design,
    usual: &Design,
    slide: &mut SceneSlide,
    (back, photo): (Option<&Back>, Option<&Photo>),
) {
    let ground = usual
        .layouts
        .get(slide.layout)
        .filter(|l| l.part.is_none())
        .map(|_| usual.rgb(&usual.background(slide.layout)));
    let mut found: BTreeMap<usize, Settled> = BTreeMap::new();
    {
        let view = View {
            design,
            slide,
            back,
            photo,
            work: Work::new(),
            points: Work::of(MAX_POINTS),
            pixels: Work::of(MAX_PIXELS),
        };
        let mut shapes: Vec<&Shape> = Vec::new();
        crate::scene::flat(&slide.shapes, &mut shapes);
        let see_through = |c: &Color| c.alpha.is_some_and(|a| a < 100_000);
        // What a text becomes, if anything of it is see-through.
        let settled = |i: usize, text: &Text, fill: Option<&Fill>, f: Rect| -> Option<Text> {
            let shape = shapes[i];
            let markers = |p: &crate::text::Para| {
                [p.style.marker_color, p.base.para.marker_color]
                    .iter()
                    .flatten()
                    .any(see_through)
            };
            let any = text.paras.iter().any(|p| {
                see_through(&p.base.chars.color)
                    || markers(p)
                    || p.runs.iter().any(|r| see_through(&r.style.color))
            });
            if !any {
                return None;
            }
            let below = &shapes[..i];
            let area = if view.varied(below, fill, &around(f, shape)) {
                words(text, f, design)
            } else {
                f
            };
            let backs = view.behind(below, fill, area, shape);
            let mut text = text.clone();
            for para in &mut text.paras {
                // What a template says itself is not written again.
                let own = para.base.clone();
                let kept = |c: &Color, of: &Color| ground.is_none() && c == of;
                for run in &mut para.runs {
                    let s = &mut run.style;
                    // Who names the soft colour asks for no see-through one.
                    let chosen = s.chosen && s.color != crate::design::muted();
                    if kept(&s.color, &own.chars.color) && !s.chosen {
                        continue;
                    }
                    let marked: Vec<(Rgb, usize)>;
                    let backs = match &s.highlight {
                        Some(h) => {
                            marked = backs
                                .iter()
                                .map(|(b, n)| (design.rgb_over(h, *b), *n))
                                .collect();
                            &marked
                        }
                        None => &backs,
                    };
                    if let Some(c) = solid(design, s.color, chosen, backs) {
                        s.color = c;
                    }
                }
                if let Some(c) = &mut para.style.marker_color
                    && own.para.marker_color.is_none_or(|of| !kept(c, &of))
                    && let Some(now) = solid(design, *c, false, &backs)
                {
                    *c = now;
                }
                // The layouts of the file are written with solid colours.
                if let Some(ground) = ground {
                    para.base = usual.solid_level(&para.base, ground);
                }
            }
            Some(text)
        };
        for (i, shape) in shapes.iter().enumerate() {
            let now = match &shape.kind {
                ShapeKind::Text(t) => {
                    settled(i, &t.text, view.fill_of(t), shape.frame).map(Settled::Text)
                }
                ShapeKind::Table(table) => {
                    let mut all = Vec::new();
                    let mut y = shape.frame.y;
                    for (r, (high, cells)) in table.rows.iter().enumerate() {
                        let mut x = shape.frame.x;
                        for (c, cell) in cells.iter().enumerate() {
                            let wide = table.columns.get(c).copied().unwrap_or(0.0);
                            let at = Rect::new(x, y, wide, *high);
                            x += wide;
                            all.extend(
                                settled(i, &cell.text, cell.fill.as_ref(), at)
                                    .map(|text| (r, c, text)),
                            );
                        }
                        y += high;
                    }
                    (!all.is_empty()).then_some(Settled::Cells(all))
                }
                ShapeKind::Chart(chart, _) => match &chart.style.text.fill {
                    Some(Fill::Solid(c)) if see_through(c) => {
                        let backs = view.behind(&shapes[..i], None, shape.frame, shape);
                        solid(design, *c, false, &backs).map(Settled::Chart)
                    }
                    _ => None,
                },
                _ => None,
            };
            found.extend(now.map(|now| (i, now)));
        }
    }
    if !found.is_empty() {
        apply(&mut slide.shapes, &mut 0, &mut found);
    }
}

/// Puts the texts back where they were found: `at` counts the shapes as
/// [`crate::scene::flat`] lists them.
fn apply(shapes: &mut [Shape], at: &mut usize, found: &mut BTreeMap<usize, Settled>) {
    for shape in shapes {
        if let ShapeKind::Group(inner) = &mut shape.kind {
            apply(inner, at, found);
            continue;
        }
        match (found.remove(at), &mut shape.kind) {
            (Some(Settled::Text(text)), ShapeKind::Text(t)) => t.text = text,
            (Some(Settled::Cells(all)), ShapeKind::Table(table)) => {
                for (r, c, text) in all {
                    table.rows[r].1[c].text = text;
                }
            }
            (Some(Settled::Chart(c)), ShapeKind::Chart(chart, _)) => {
                chart.style.text.fill = Some(Fill::Solid(c));
            }
            _ => {}
        }
        *at += 1;
    }
}

/// Checks one slide and adds what it finds to `out`.
pub fn slide(
    design: &Design,
    slide: &SceneSlide,
    (back, photo): (Option<&Back>, Option<&Photo>),
    out: &mut Vec<Problem>,
) {
    let (width, height) = (design.size.width, design.size.height);
    // Looked at once per shape, not once per pair of shapes.
    // Groups are looked into: what counts is what they hold.
    let mut shapes: Vec<&Shape> = Vec::new();
    crate::scene::flat(&slide.shapes, &mut shapes);
    let solid: Vec<bool> = shapes
        .iter()
        .map(|s| has_content(s) && !s.decorative && !s.unseen)
        .collect();
    // What each shape takes up: of a placeholder whose place the template
    // gives, only where its words are.
    let taken: Vec<Rect> = shapes
        .iter()
        .map(|s| match &s.kind {
            ShapeKind::Text(t)
                if back.is_some() && t.inherit_frame && t.fill.is_none() && s.rotate == 0.0 =>
            {
                words(
                    &t.text,
                    crate::draw::text_room(&t.geometry, s.frame),
                    design,
                )
            }
            // Of one that lies on its side it is known well enough.
            _ if (s.rotate.rem_euclid(180.0) - 90.0).abs() < 1.0 => around(s.frame, s),
            _ => s.frame,
        })
        .collect();
    // The smallest text of each element that has text too small to read.
    let mut small: BTreeMap<&str, f64> = BTreeMap::new();
    // Likewise the text that stands out least from its background.
    let mut faint: BTreeMap<&str, Faint> = BTreeMap::new();
    let mut charts: BTreeSet<&str> = BTreeSet::new();
    let mut note = |path, ratio: f64, need: f64, cell| {
        let least = faint.entry(path).or_insert((ratio, need, cell));
        if ratio < least.0 {
            *least = (ratio, need, cell);
        }
    };
    let mut covering: BTreeSet<&str> = BTreeSet::new();
    // An icon and its background leave the slide together.
    let mut beyond: BTreeSet<&str> = BTreeSet::new();
    let view = View {
        design,
        slide,
        back,
        photo,
        work: Work::new(),
        points: Work::of(MAX_POINTS),
        pixels: Work::of(MAX_PIXELS),
    };
    for (i, shape) in shapes.iter().copied().enumerate() {
        // What is kept above the slide on purpose is not looked at.
        if shape.unseen {
            continue;
        }
        let path = if shape.path.is_empty() {
            slide.path.as_str()
        } else {
            shape.path.as_str()
        };
        let (f, own) = (shape.frame, taken[i]);

        // Turned shapes reach further than their frame says, and some are
        // meant to run over the edge; one that has its middle beyond it is
        // lost.
        let middle = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        if shape.rotate != 0.0
            && (!shape.decorative || shape.icon)
            && !((0.0..=width).contains(&middle.0) && (0.0..=height).contains(&middle.1))
            && beyond.insert(path)
        {
            push(
                out,
                path,
                format!("\"{}\" was turned out of the slide", shape.name),
                "move it, or what it was turned with, towards the middle",
            );
        }
        if shape.rotate == 0.0
            && (!shape.decorative || shape.icon)
            && (own.x < -0.5
                || own.y < -0.5
                || own.right() > width + 0.5
                || own.bottom() > height + 0.5)
            && (beyond.insert(path) || !shape.icon)
        {
            push(
                out,
                path,
                format!(
                    "\"{}\" reaches beyond the slide ({:.0} by {:.0} points)",
                    shape.name, width, height
                ),
                "move it or make it smaller",
            );
        }

        if solid[i] {
            for (other, at) in shapes[..i]
                .iter()
                .zip(&taken)
                .zip(&solid)
                .filter(|(_, s)| **s)
                .map(|(o, _)| o)
            {
                if shape.rides.is_some()
                    || other.rides.is_some()
                    || shape.part_of.is_some() && shape.part_of == other.part_of
                {
                    continue;
                }
                let smaller = (own.w * own.h).min(at.w * at.h);
                if smaller > 0.0
                    && own.overlap(at) > smaller * 0.1
                    && shape.path != other.path
                    && covering.insert(path)
                {
                    push(
                        out,
                        path,
                        format!("\"{}\" lies on top of \"{}\"", shape.name, other.name),
                        "place them side by side, or leave the placement to the layout",
                    );
                    break;
                }
            }
        }

        // The footer stands where the template puts it.
        if path != "/footer"
            && !covering.contains(path)
            && let Some(what) = covered(&view, shape)
        {
            covering.insert(path);
            push(
                out,
                path,
                format!("\"{}\" lies on top of {what} of the template", shape.name),
                "leave that place free, make the text shorter, or choose another \"layout\"",
            );
        }

        match &shape.kind {
            ShapeKind::Table(table) => {
                let mut y = f.y;
                for (r, (high, cells)) in table.rows.iter().enumerate() {
                    let mut x = f.x;
                    for (c, cell) in cells.iter().enumerate() {
                        let wide = table.columns.get(c).copied().unwrap_or(0.0);
                        let at = Rect::new(
                            x,
                            y,
                            table.columns[c.min(table.columns.len())..]
                                .iter()
                                .take(cell.colspan.max(1) as usize)
                                .sum(),
                            table.rows[r..]
                                .iter()
                                .take(cell.rowspan.max(1) as usize)
                                .map(|row| row.0)
                                .sum(),
                        );
                        x += wide;
                        if cell.merged_across || cell.merged_down || cell.text.is_blank() {
                            continue;
                        }
                        let fill = cell.fill.as_ref();
                        let worst = palest(&view, &shapes[..i], (&cell.text, fill), at, shape);
                        if let Some((ratio, need)) = worst {
                            note(path, ratio, need, Some((r + 1, c + 1)));
                        }
                    }
                    y += high;
                }
                continue;
            }
            // Labels on bars and slices fit their colour; the axes, the
            // legend and the title stand on what is behind the chart.
            ShapeKind::Chart(chart, _) => {
                if let Some(Fill::Solid(ink)) = &chart.style.text.fill
                    && let Some(ratio) = least(&view.behind(&shapes[..i], None, f, shape), |back| {
                        contrast(design.rgb_over(ink, back), back)
                    })
                    && ratio < MIN_CONTRAST - 0.05
                {
                    charts.insert(path);
                    note(path, ratio, MIN_CONTRAST, None);
                }
                continue;
            }
            _ => {}
        }
        let ShapeKind::Text(t) = &shape.kind else {
            continue;
        };
        if shape.icon
            && let Some(color) = [
                t.line.as_ref().and_then(|l| l.fill.as_ref()),
                t.fill.as_ref(),
            ]
            .into_iter()
            .flatten()
            .find_map(|f| match f {
                Fill::Solid(c) => Some(c),
                _ => None,
            })
            && let Some(ratio) = least(&view.behind(&shapes[..i], None, f, shape), |back| {
                contrast(design.rgb_over(color, back), back)
            })
        {
            // One that only decorates has to be seen, not to be read.
            let need = if shape.decorative { 1.5 } else { 3.0 };
            if ratio < need - 0.05 {
                push(
                    out,
                    path,
                    format!(
                        "the icon has a contrast of {ratio:.1} to 1 against its background; {need:.1} to 1 is the least"
                    ),
                    "give it a \"color\" or a \"background\" that stands out",
                );
            }
        }
        if t.text.is_blank() {
            continue;
        }
        if let Some(size) = t.text.smallest().filter(|s| *s < MIN_READABLE_PT - 0.01) {
            let least = small.entry(path).or_insert(size);
            *least = least.min(size);
        }
        let of = (&t.text, view.fill_of(t));
        match contrasts(&view, &shapes[..i], of, f, shape) {
            Some(all) => {
                for (ratio, need) in all {
                    if is_weak(ratio, need) {
                        note(path, ratio, need, None);
                    }
                }
            }
            // The template was made for its own colours.
            None if slide.turned && view.back.is_some() => push(
                out,
                path,
                "what the template draws behind this text cannot be looked at here, and \"tone\" or \"background\" turned its colours around".into(),
                "look at the slide in PowerPoint, or leave its colours as they are",
            ),
            None => {}
        }
    }
    if [&view.work, &view.points, &view.pixels]
        .iter()
        .any(|w| w.fell_short())
    {
        push(
            out,
            &slide.path,
            "the slide holds so much that not everything was checked exactly: some colours behind texts and some signs of the template were not looked at".into(),
            "split the slide, and look at it yourself",
        );
    }
    for (path, (ratio, need, cell)) in faint {
        let place = cell.map_or(String::new(), |(r, c)| format!(" in row {r}, column {c}"));
        push(
            out,
            path,
            format!(
                "text{place} has a contrast of {ratio:.1} to 1 against its background; {need:.1} to 1 is the least"
            ),
            if charts.contains(path) {
                "put an element with a plain fill behind the chart, or choose another layout or background"
            } else {
                "use a darker or lighter colour for the text"
            },
        );
    }
    for (path, size) in small {
        push(
            out,
            path,
            format!(
                "text of {size:.1} points is hard to read; {MIN_READABLE_PT:.0} points is the least"
            ),
            if path == "/footer" {
                "the design sets this size; a template can be changed to use larger text"
            } else if path.ends_with("/diagram")
                || path.ends_with("/source") && path != format!("{}/source", slide.path)
            {
                "give the diagram more room, shorten its labels, or split it over several slides; a flowchart can also run the other way (LR or TB)"
            } else {
                "shorten the text or split the slide"
            },
        );
    }
}
