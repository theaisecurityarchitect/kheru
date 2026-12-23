//! The elements a slide is made of: pictures, tables, charts and the
//! composed ones such as key figures, timelines and cards.

use std::collections::HashSet;

use kheru_ooxml::chart::{self as c, Chart, Plot, PlotKind};
use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::drawing::{Fill, Geometry, Line};
use kheru_ooxml::image::{Format, base64, sniff};
use kheru_ooxml::units::Emu;

use crate::layout::{Builder, MIN_SCALE, fill_of, line_of, rounded};
use crate::media::Play;
use crate::model::{
    Align, AxisChoice, AxisSpec, Block, Cards, ChartEl, ChartKind, Fit, Inline, LabelPos,
    LabelSpec, LegendPos, Mask, Member, NumberItem, Picture, PictureFit, Quote, Span, Stacking,
    State, Status, TableEl, TableStyle, TextStyle, TimelineItem, Trend, Trending, VAlign,
};
use crate::scene::{
    Media, Ph, PictureShape, Rect, Shape, ShapeKind, TableCell, TableShape, TextShape,
};
use crate::text::{Para, Text, measure, natural_width};

pub(crate) const FAILED: usize = usize::MAX;

/// The colour that stands for a state, as a fill or as text.
fn state_color(state: State, dark: bool, as_text: bool) -> Color {
    // Fills carry white text; text on a light card has to be darker than a
    // fill, and text on a dark one brighter.
    let pick = |fill: u32, on_light: u32, on_dark: u32| {
        let v = match (as_text, dark) {
            (false, _) => fill,
            (true, false) => on_light,
            (true, true) => on_dark,
        };
        Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    };
    match state {
        State::Good | State::Done => pick(0x15803D, 0x166534, 0x4ADE80),
        State::Warning => pick(0xB45309, 0x92400E, 0xFBBF24),
        State::Bad => pick(0xB91C1C, 0x991B1B, 0xF87171),
        State::Active => Color::scheme(SchemeColor::Accent(1)),
        State::Neutral | State::Planned => {
            if as_text {
                Color::scheme(SchemeColor::Tx1).with_alpha(0.65)
            } else {
                Color::rgb(0x64, 0x74, 0x8B)
            }
        }
    }
}

fn state_word(state: State, lang: Option<&str>) -> &'static str {
    let german = lang.is_some_and(|l| l.to_lowercase().starts_with("de"));
    match (state, german) {
        (State::Good, false) => "On track",
        (State::Good, true) => "Im Plan",
        (State::Warning, false) => "At risk",
        (State::Warning, true) => "Risiko",
        (State::Bad, false) => "Off track",
        (State::Bad, true) => "Kritisch",
        (State::Done, false) => "Done",
        (State::Done, true) => "Erledigt",
        (State::Active, false) => "In progress",
        (State::Active, true) => "In Arbeit",
        (State::Planned, false) => "Planned",
        (State::Planned, true) => "Geplant",
        (State::Neutral, _) => "–",
    }
}

/// Whether a number format holds only what number formats are made of.
pub(crate) fn is_number_format(f: &str) -> bool {
    !f.is_empty()
        && f.chars().count() <= 64
        && f.chars()
            .all(|ch| ch.is_alphanumeric() || " #,.%?_-+()[]$€£¥\"';:/*@\\°".contains(ch))
        && format_parts(f).is_some_and(|n| n <= 4)
}

/// How many parts a number format has, for numbers above zero, below zero
/// and so on. None if quotes or brackets in it stay open.
pub(crate) fn format_parts(f: &str) -> Option<usize> {
    let mut parts = 1;
    let mut chars = f.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                chars.find(|c| *c == '"')?;
            }
            '[' => {
                chars.find(|c| *c == ']')?;
            }
            ']' => return None,
            // The next sign stands for itself.
            '\\' | '_' | '*' => {
                chars.next()?;
            }
            ';' => parts += 1,
            _ => {}
        }
    }
    Some(parts)
}

/// The same text with every number kept together with its unit: in a narrow
/// card "2.40 M€" would leave the unit alone in a line.
fn with_unit(text: &Inline) -> Inline {
    let one = |t: &str| {
        let mut out = String::with_capacity(t.len());
        for (i, word) in t.split(' ').enumerate() {
            if i > 0 {
                let unit = word.chars().count() <= 5
                    && word.contains(['%', '‰', '€', '$', '£', '¥', '°'])
                    && !word.contains(|c: char| c.is_ascii_digit());
                let after = out.ends_with(|c: char| c.is_ascii_digit());
                out.push(if unit && after { '\u{a0}' } else { ' ' });
            }
            out.push_str(word);
        }
        out
    };
    let spans = text.0.iter().map(|s| match s {
        Span::Text(t) => Span::Text(one(t)),
        other => other.clone(),
    });
    Inline(spans.collect())
}

/// Where the icon of a card stands, and how large it is at most.
#[derive(Debug, Clone, Copy)]
struct Badge {
    beside: bool,
    side: f64,
}

/// The longer side of the bitmap of an SVG, in pixels.
const BITMAP_SIDE: usize = 1600;
/// How long drawing one may take.
const MAX_BITMAP_TIME: std::time::Duration = std::time::Duration::from_secs(10);

/// What a chart is called, and the properties it has no use for, with whether
/// they are given. Histograms and box plots look at theirs themselves.
fn idle_words(e: &ChartEl) -> (String, Vec<(String, bool)>) {
    use ChartKind as K;
    let word = format!("{} chart", e.kind.as_str().replace('_', " "));
    if matches!(e.kind, K::Histogram | K::BoxPlot) {
        return (word, Vec::new());
    }
    // A series without a kind of its own has that of the chart.
    let has = |kinds: &[ChartKind]| {
        e.series.is_empty() && kinds.contains(&e.kind)
            || e.series.iter().any(|s| {
                let kind = s.kind.map_or(e.kind.as_str(), |k| k.as_str());
                kinds.iter().any(|n| n.as_str() == kind)
            })
    };
    let bars = has(&[K::Column, K::Bar, K::Waterfall, K::Funnel, K::Pareto]);
    let mut out = vec![
        ("gap".to_owned(), e.gap.is_some() && !bars),
        ("hole".to_owned(), e.hole.is_some() && !has(&[K::Doughnut])),
        ("filled".to_owned(), e.filled && !has(&[K::Radar])),
    ];
    // Said once, of the first series it is true for.
    let x = e.series.iter().position(|s| !s.x.is_empty());
    let sizes = e.series.iter().position(|s| !s.sizes.is_empty());
    for (key, at, used) in [
        ("x", x, has(&[K::Scatter, K::Bubble])),
        ("sizes", sizes, has(&[K::Bubble])),
    ] {
        if let Some(i) = at {
            out.push((format!("series/{i}/{key}"), !used));
        }
    }
    (word, out)
}

impl Builder<'_> {
    // ----- pictures -----

    /// Finds a picture among the files handed over, checks it and remembers it.
    pub(crate) fn load(&mut self, src: &str, path: &str) -> Option<usize> {
        if let Some(i) = self.media_index.get(src) {
            return (*i != FAILED).then_some(*i);
        }
        self.media_index.insert(src.to_owned(), FAILED);
        self.tried.push((false, src.to_owned()));
        let most = self.limits.max_picture_bytes;
        let data = self.bytes(src, path, most, "a picture", "data:image/png")?;
        let (data, lies_wrong) = self.upright(data);
        let index = self.keep(data, path)?;
        if lies_wrong {
            self.warn(
                path,
                "the photo is stored turned or mirrored and only notes how to show it, which PowerPoint does not heed; it is too large or too unusual to be turned here",
                Some("save the photo the right way up, for example with a program for pictures"),
            );
        }
        self.media_index.insert(src.to_owned(), index);
        Some(index)
    }

    /// Turns a photo that is stored on its side, and says whether it still
    /// lies wrong: if it cannot be read, or there is no time left.
    fn upright(&self, data: Vec<u8>) -> (Vec<u8>, bool) {
        if !kheru_ooxml::image::lies_wrong(&data) {
            return (data, false);
        }
        let late = self
            .deadline
            .is_some_and(|d| std::time::Instant::now() >= d);
        let turned = sniff(&data, self.limits.max_picture_side, &self.limits.package)
            .ok()
            .filter(|_| !late)
            .and_then(|info| kheru_view::upright(&data, &info));
        match turned {
            Some(data) => (data, false),
            None => (data, true),
        }
    }

    /// Draws a picture unless it was drawn before.
    pub(crate) fn drawn(
        &mut self,
        key: &str,
        path: &str,
        draw: impl FnOnce() -> Vec<u8>,
    ) -> Option<usize> {
        if let Some(i) = self.drawn_index.get(key) {
            return Some(*i);
        }
        let index = self.keep(draw(), path)?;
        self.drawn_index.insert(key.to_owned(), index);
        Some(index)
    }

    /// The bytes of a file that was handed over, or of a `data:` address.
    pub(crate) fn bytes(
        &mut self,
        src: &str,
        path: &str,
        most: u64,
        what: &str,
        address: &str,
    ) -> Option<Vec<u8>> {
        let too_large = format!("{what} is at most {most} bytes");
        let data: Vec<u8> = if let Some(rest) = src.strip_prefix("data:") {
            let Some((meta, body)) = rest.split_once(',') else {
                self.error(path, "the data address has no content", None);
                return None;
            };
            if !meta.ends_with(";base64") {
                self.error(
                    path,
                    "a data address must be base64",
                    Some(&format!("{address};base64,...")),
                );
                return None;
            }
            if body.len() as u64 / 4 * 3 > most.saturating_add(16) {
                self.error(path, too_large, None);
                return None;
            }
            match base64(body) {
                Some(d) => d,
                None => {
                    self.error(path, "the data address is not valid base64", None);
                    return None;
                }
            }
        } else {
            match self.assets.get(src) {
                Some(d) if d.len() as u64 > most => {
                    self.error(path, too_large, None);
                    return None;
                }
                Some(d) => d.clone(),
                None => {
                    let names: Vec<&str> =
                        self.assets.keys().map(String::as_str).take(12).collect();
                    let hint = if names.is_empty() {
                        "no files were handed over; pass them with the request".to_owned()
                    } else {
                        crate::decode::closest(src, names.iter().copied()).map_or_else(
                            || format!("files handed over: {}", names.join(", ")),
                            |c| format!("did you mean \"{c}\"?"),
                        )
                    };
                    let short: String = src.chars().take(80).collect();
                    self.error(
                        path,
                        format!("no file named \"{short}\" was handed over"),
                        Some(&hint),
                    );
                    return None;
                }
            }
        };
        if data.len() as u64 > most {
            self.error(path, too_large, None);
            return None;
        }
        Some(data)
    }

    /// Whether there is room for another file of that size.
    pub(crate) fn make_room(&mut self, bytes: usize, path: &str) -> Option<()> {
        if self.media_bytes.saturating_add(bytes as u64) > self.limits.max_media_bytes {
            self.error(
                path,
                format!(
                    "all pictures, sounds and films together are at most {} bytes",
                    self.limits.max_media_bytes
                ),
                None,
            );
            return None;
        }
        if self.media.len() + self.clips.len() >= self.limits.max_pictures {
            self.error(
                path,
                format!(
                    "a presentation has at most {} different pictures, sounds and films",
                    self.limits.max_pictures
                ),
                None,
            );
            return None;
        }
        Some(())
    }

    /// The picture as it would be kept.
    fn plain(&self, data: Vec<u8>) -> Vec<u8> {
        match sniff(&data, self.limits.max_picture_side, &self.limits.package) {
            Ok(info) if info.format == Format::Svg => {
                kheru_ooxml::notes::plain_svg(data, &self.limits.package)
            }
            _ => kheru_ooxml::notes::plain_picture(data),
        }
    }

    /// Keeps a picture unless there is the same one already.
    pub(crate) fn keep_once(&mut self, data: &[u8], path: &str) -> Option<usize> {
        let data = self.plain(data.to_vec());
        match self.media.iter().position(|m| m.data == data) {
            Some(i) => Some(i),
            None => self.keep(data, path),
        }
    }

    /// Checks a picture and keeps it.
    fn keep(&mut self, data: Vec<u8>, path: &str) -> Option<usize> {
        self.make_room(data.len(), path)?;
        let info = match sniff(&data, self.limits.max_picture_side, &self.limits.package) {
            Ok(i) => i,
            Err(e) => {
                self.error(path, e.to_string(), None);
                return None;
            }
        };
        // Where and when a photo was taken is nobody else's business.
        let data = match info.format {
            Format::Svg => kheru_ooxml::notes::plain_svg(data, &self.limits.package),
            _ => kheru_ooxml::notes::plain_picture(data),
        };
        // Only pictures that are used count towards the sum.
        self.media_bytes += data.len() as u64;
        self.media.push(Media { data, info });
        Some(self.media.len() - 1)
    }

    /// How long something may be done with an SVG.
    fn bitmap_time(&self) -> std::time::Duration {
        self.deadline.map_or(MAX_BITMAP_TIME, |d| {
            d.saturating_duration_since(std::time::Instant::now())
                .min(MAX_BITMAP_TIME)
        })
    }

    /// The bitmap of an SVG, drawn once for each, and what in it is not as it
    /// should be, told once for each. One that could not be drawn is not
    /// tried again.
    fn bitmap_of(&mut self, media: usize, path: &str) -> Option<usize> {
        let hint = if path.contains("/background_picture") {
            "use a PNG or JPEG as the background if that matters"
        } else {
            "add \"fallback\" with a PNG or JPEG of the picture"
        };
        let (index, lacks) = match self.bitmaps.get(&media) {
            Some(known) => known.clone(),
            None => {
                let drawn = kheru_view::draw_svg(
                    &self.media[media].data,
                    BITMAP_SIDE,
                    self.limits.max_picture_side,
                    &self.limits.package,
                    self.bitmap_time(),
                );
                let new = match drawn {
                    Ok(d) => {
                        // Without room for it there is no use in drawing it
                        // once more.
                        self.bitmaps.insert(media, (None, None));
                        let lacks = (!d.notes.is_empty()).then(|| {
                            format!(
                                "programs that cannot show SVG, such as PowerPoint before 2016, show a bitmap that differs from it in: {}",
                                d.notes.join("; ")
                            )
                        });
                        (Some(self.keep(d.png, path)?), lacks)
                    }
                    Err(_) => (
                        None,
                        Some("the SVG could not be drawn as a bitmap in the time there is; programs that cannot show SVG, such as PowerPoint before 2016, show nothing here".to_owned()),
                    ),
                };
                self.bitmaps.insert(media, new.clone());
                new
            }
        };
        if let Some(lacks) = lacks
            && self.svg_told.insert((media, true))
        {
            self.warn(path, lacks, Some(hint));
        }
        index
    }

    /// Finds the bitmap that stands in for an SVG where SVG cannot be shown.
    pub(crate) fn load_fallback(
        &mut self,
        media: usize,
        fallback: Option<&str>,
        path: &str,
    ) -> Option<usize> {
        let info = self.media[media].info;
        if info.format == Format::Svg && self.svg_told.insert((media, false)) {
            let lacks = kheru_view::svg_lacks(
                &self.media[media].data,
                &self.limits.package,
                self.bitmap_time(),
            );
            if !lacks.is_empty() {
                self.warn(
                    path,
                    format!("PowerPoint does not show in this SVG: {}", lacks.join("; ")),
                    Some("change it in the drawing, for example by turning text and effects into outlines, or use a PNG"),
                );
            }
        }
        let Some(src) = fallback else {
            return (info.format == Format::Svg)
                .then(|| self.bitmap_of(media, path))
                .flatten();
        };
        let at = format!("{path}/fallback");
        if info.format != Format::Svg {
            self.error(&at, "only an SVG takes a fallback", Some("leave it out"));
            return None;
        }
        let index = self.load(src, &at)?;
        let other = self.media[index].info;
        if other.format == Format::Svg {
            self.error(
                &at,
                "the fallback is an SVG itself",
                Some("use a PNG or JPEG"),
            );
            return None;
        }
        let aspect = |i: kheru_ooxml::image::Info| f64::from(i.width) / f64::from(i.height);
        if (aspect(other) / aspect(info) - 1.0).abs() > 0.03 {
            self.warn(
                &at,
                "the fallback has other proportions than the SVG and will be distorted",
                None,
            );
        }
        Some(index)
    }

    /// Width divided by height of a picture, if it can be loaded. Problems
    /// are reported when the picture is placed.
    pub(crate) fn aspect(&mut self, src: &str) -> Option<f64> {
        // If the picture cannot be loaded, the attempt is forgotten, so that
        // the problem is reported with the right path when it is placed.
        let index = self.trial(|b| b.load(src, ""));
        let info = self.media.get(index?)?.info;
        Some(f64::from(info.width) / f64::from(info.height))
    }

    pub(crate) fn picture(
        &mut self,
        e: &Picture,
        frame: Rect,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let Some(index) = self.load(&e.src, &format!("{path}/src")) else {
            return;
        };
        self.picture_of(e, index, None, frame, path, ph, out);
    }

    /// A picture, or the film or sound it stands for with the proportions
    /// of that.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn picture_of(
        &mut self,
        e: &Picture,
        index: usize,
        play: Option<(Play, f64)>,
        frame: Rect,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let fallback = self.load_fallback(index, e.fallback.as_deref(), path);
        let info = self.media[index].info;
        let aspect = play
            .as_ref()
            .map_or(f64::from(info.width) / f64::from(info.height), |p| p.1);
        let (name, missing) = match play.as_ref().map(|(p, _)| p.video) {
            None => (
                "Picture",
                "add \"alt\" with a sentence that says what the picture shows, or \"alt\": \"\" for decoration",
            ),
            Some(true) => (
                "Video",
                "add \"alt\" with a sentence that says what the film shows",
            ),
            Some(false) => (
                "Sound",
                "add \"alt\" with a sentence that says what is to be heard",
            ),
        };
        let s = self.scale();
        let caption_h = if e.caption.is_empty() { 0.0 } else { 26.0 * s };
        let mut area = Rect::new(frame.x, frame.y, frame.w, (frame.h - caption_h).max(1.0));
        if e.mask == Mask::Circle {
            let d = area.w.min(area.h);
            area = Rect::new(
                area.x + (area.w - d) / 2.0,
                area.y + (area.h - d) / 2.0,
                d,
                d,
            );
        }
        let frame_aspect = area.w / area.h;
        let mut crop = [0.0; 4];
        let fit = if e.mask == Mask::Circle {
            PictureFit::Cover
        } else {
            e.fit
        };
        match fit {
            PictureFit::Contain => {
                if frame_aspect > aspect {
                    let w = area.h * aspect;
                    area = Rect::new(area.x + (area.w - w) / 2.0, area.y, w, area.h);
                } else {
                    let h = area.w / aspect;
                    area = Rect::new(area.x, area.y + (area.h - h) / 2.0, area.w, h);
                }
            }
            PictureFit::Cover => {
                if frame_aspect > aspect {
                    let cut = (1.0 - aspect / frame_aspect) / 2.0;
                    crop = [0.0, cut, 0.0, cut];
                } else {
                    let cut = (1.0 - frame_aspect / aspect) / 2.0;
                    crop = [cut, 0.0, cut, 0.0];
                }
            }
            PictureFit::Stretch => {}
        }
        // A bitmap shown much larger than it is looks blurred.
        let shown_px = area.w * (1.0 - crop[0] - crop[2]).max(0.01);
        if play.is_none()
            && info.format != Format::Svg
            && f64::from(info.width) / (area.w / 72.0) < 60.0
            && shown_px > 0.0
        {
            self.warn(
                path,
                format!(
                    "the picture has {}x{} pixels and is shown {:.0} points wide: it will look blurred",
                    info.width, info.height, area.w
                ),
                Some("use a larger picture or show it smaller"),
            );
        }
        let opacity = match e.opacity {
            Some(o) if (0.0..=1.0).contains(&o) => o,
            Some(_) => {
                self.error(&format!("{path}/opacity"), "opacity goes from 0 to 1", None);
                1.0
            }
            None => 1.0,
        };
        let mut shape = Shape::new(
            name,
            area,
            ShapeKind::Picture(Box::new(PictureShape {
                media: index,
                fallback,
                crop,
                mask: e.mask,
                opacity,
                line: e
                    .stroke
                    .as_ref()
                    .map(|st| line_of(st, Color::scheme(SchemeColor::Tx1).with_alpha(0.3), 1.0)),
                effects: self.finish(&e.finish, area, path),
                ph,
                play: play.map(|p| Box::new(p.0)),
            })),
        );
        shape.path = path.to_owned();
        match self.described(e.alt.as_deref(), path) {
            Some(alt) => {
                shape.decorative = alt.is_empty();
                shape.alt = Some(alt);
            }
            None => self.warn(
                path,
                format!("the {} has no description", name.to_lowercase()),
                Some(missing),
            ),
        }
        if let Some(r) = e.place.rotate.filter(|r| r.is_finite()) {
            shape.rotate = r;
        }
        if let Some(n) = e
            .place
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
        out.push(shape);
        if !e.caption.is_empty() {
            let size = self.pt(12.0);
            let ink = Color::scheme(SchemeColor::Tx1).with_alpha(0.65);
            let para = self.line(
                &e.caption,
                size,
                false,
                ink,
                Align::Center,
                &format!("{path}/caption"),
            );
            let at = Rect::new(
                frame.x,
                area.bottom() + 4.0 * s,
                frame.w,
                caption_h - 4.0 * s,
            );
            out.push(self.label(
                "Caption",
                at,
                vec![para],
                VAlign::Top,
                &format!("{path}/caption"),
            ));
        }
    }

    // ----- tables -----

    fn build_table(
        &mut self,
        t: &TableEl,
        width: f64,
        max_height: f64,
        ink: Color,
        path: &str,
    ) -> Option<TableShape> {
        let s = self.scale();
        if t.header.is_empty() && !path.is_empty() {
            self.warn(
                path,
                "the table has no header row",
                Some("name the columns with \"header\": a screen reader says them with every cell"),
            );
        }
        if t.header.len() > 1 && t.rows.is_empty() && !path.is_empty() {
            self.warn(
                &format!("{path}/header"),
                format!(
                    "all {} rows are in \"header\" and none in \"rows\", so the whole table looks like a header",
                    t.header.len()
                ),
                Some("leave only the first row in \"header\" and put the others in \"rows\""),
            );
        }
        let all: Vec<(&Vec<crate::model::CellSpec>, u8, String)> = t
            .header
            .iter()
            .enumerate()
            .map(|(i, r)| (r, 0u8, format!("{path}/header/{i}")))
            .chain(
                t.rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| (r, 1, format!("{path}/rows/{i}"))),
            )
            .chain(
                t.footer
                    .iter()
                    .enumerate()
                    .map(|(i, r)| (r, 2, format!("{path}/footer/{i}"))),
            )
            .collect();
        if all.is_empty() {
            self.error(path, "the table has no rows", None);
            return None;
        }
        let widest = all
            .iter()
            .map(|(r, _, _)| {
                r.iter()
                    .map(|cell| cell.0.colspan.clamp(1, 64) as usize)
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        let weights: Vec<f64> = match t.columns.0.as_slice() {
            [] => vec![1.0; widest],
            [n] if n.fract() == 0.0 && *n >= 1.0 && *n <= 64.0 => vec![1.0; *n as usize],
            list => list
                .iter()
                .map(|w| if w.is_finite() && *w > 0.0 { *w } else { 1.0 })
                .collect(),
        };
        let ncols = weights.len();
        if ncols == 0
            || ncols > self.limits.max_table_columns
            || all.len() > self.limits.max_table_rows
        {
            self.error(
                path,
                format!(
                    "a table has 1 to {} columns and up to {} rows",
                    self.limits.max_table_columns, self.limits.max_table_rows
                ),
                Some("split the table over several slides"),
            );
            return None;
        }
        let total: f64 = weights.iter().sum();
        let columns: Vec<f64> = weights.iter().map(|w| width * w / total).collect();

        // Lines of tables are mixed with the background here: programs
        // differ in whether they honour see-through borders.
        let hair = Line::solid(
            self.over_background(ink.with_alpha(0.18)),
            Emu::from_pt(0.75),
        );
        let strong = Line::solid(ink, Emu::from_pt(1.25));
        let grid = Line::solid(
            self.over_background(ink.with_alpha(0.3)),
            Emu::from_pt(0.75),
        );
        let accent = Color::scheme(SchemeColor::Accent(1));
        let on_panel = self.design.on_panel;
        let pad = [9.0 * s, 5.0 * s, 9.0 * s, 5.0 * s];
        let base_size = self.pt(14.0);

        // Which grid cells are taken by a cell that spans rows from above.
        let mut taken = vec![vec![false; ncols]; all.len()];
        let mut rows: Vec<(f64, Vec<TableCell>)> = Vec::new();
        let nrows = all.len();
        let mut body_index = 0usize;
        for (r, (cells, zone, row_path)) in all.iter().enumerate() {
            let striped_row = *zone == 1 && body_index % 2 == 1;
            if *zone == 1 {
                body_index += 1;
            }
            let mut row: Vec<Option<TableCell>> = vec![None; ncols];
            let mut col = 0usize;
            for (ci, spec) in cells.iter().enumerate() {
                while col < ncols && taken[r][col] {
                    col += 1;
                }
                let cell_path = format!("{row_path}/{ci}");
                if col >= ncols {
                    self.error(
                        &cell_path,
                        format!("the row has more cells than the table has columns ({ncols})"),
                        Some("remove cells, or give the table more columns"),
                    );
                    break;
                }
                let cell = &spec.0;
                let colspan = (cell.colspan.max(1) as usize).min(ncols - col);
                let rowspan = (cell.rowspan.max(1) as usize).min(nrows - r);
                if cell.colspan as usize > ncols - col || cell.rowspan as usize > nrows - r {
                    self.error(&cell_path, "the cell spans beyond the table", None);
                }
                if taken[r][col..col + colspan].iter().any(|t| *t) {
                    self.error(
                        &cell_path,
                        "the cell spans over a cell that a cell above it already covers",
                        Some("make one of the two cells span less"),
                    );
                    break;
                }
                // Text.
                let mut style = t.style.merged(&cell.style);
                if style.align.is_none() {
                    style.align = t.column_align.get(col).or(t.column_align.last()).copied();
                }
                let emphasised = *zone != 1 || (t.first_column && col == 0);
                if emphasised && style.weight.is_none() {
                    style.weight = Some(crate::values::Weight(700));
                }
                let header_fill = *zone == 0 && t.look == TableStyle::Striped;
                let color = if header_fill { on_panel } else { ink };
                let blocks: Vec<(&Block, usize)> = cell.content.0.iter().zip(0..).collect();
                let mut text = self.free_text(
                    &blocks,
                    base_size,
                    color,
                    &style,
                    &format!("{cell_path}/content"),
                );
                text.insets = pad;
                text.anchor = cell.valign.unwrap_or(VAlign::Middle);
                text.fit = crate::model::Fit::Report;
                // Fill and borders by the look of the table.
                let mut fill = cell.fill.as_ref().map(fill_of);
                let mut borders: [Option<Line>; 4];
                let none = Some(Line::none());
                let last_row = r + rowspan >= nrows;
                match t.look {
                    TableStyle::Lines => {
                        borders = [none.clone(), none.clone(), none.clone(), Some(hair.clone())];
                        if *zone == 0 {
                            borders[3] = Some(strong.clone());
                        }
                        if *zone == 2 {
                            borders[2] = Some(strong.clone());
                            borders[3] = none.clone();
                        }
                        if last_row && *zone == 1 && t.footer.is_empty() {
                            borders[3] = none.clone();
                        }
                    }
                    TableStyle::Striped => {
                        borders = [none.clone(), none.clone(), none.clone(), none.clone()];
                        if fill.is_none() {
                            if *zone == 0 {
                                fill = Some(Fill::Solid(accent));
                            } else if striped_row {
                                fill = Some(Fill::Solid(Color::scheme(SchemeColor::Bg2)));
                            }
                        }
                        if *zone == 2 {
                            borders[2] = Some(strong.clone());
                        }
                    }
                    TableStyle::Grid => {
                        borders = [
                            Some(grid.clone()),
                            Some(grid.clone()),
                            Some(grid.clone()),
                            Some(grid.clone()),
                        ];
                        if fill.is_none() && *zone != 1 {
                            fill = Some(Fill::Solid(Color::scheme(SchemeColor::Bg2)));
                        }
                    }
                    TableStyle::Plain => {
                        borders = [none.clone(), none.clone(), none.clone(), none.clone()];
                    }
                }
                if fill.is_none() {
                    fill = Some(Fill::None);
                }
                for (dr, taken_row) in taken.iter_mut().enumerate().skip(r).take(rowspan) {
                    for (dc, slot) in taken_row.iter_mut().enumerate().skip(col).take(colspan) {
                        *slot = true;
                        if dr == r && dc == col {
                            continue;
                        }
                        // Covered cells are written by the rows they are in.
                        let _ = dc;
                    }
                }
                row[col] = Some(TableCell {
                    text,
                    colspan: colspan as u32,
                    rowspan: rowspan as u32,
                    merged_across: false,
                    merged_down: false,
                    fill,
                    borders,
                });
                col += colspan;
            }
            let filled = (0..ncols).filter(|c| taken[r][*c]).count();
            if filled < ncols && cells.len() < ncols {
                self.warn(
                    row_path,
                    format!("the row fills {filled} of the {ncols} columns of the table"),
                    Some("add the cells that are missing, \"\" for an empty one, or let a cell reach over several columns with \"colspan\""),
                );
            }
            rows.push((
                0.0,
                row.into_iter()
                    .map(|c| c.unwrap_or_else(blank_cell))
                    .collect(),
            ));
        }
        // Mark the cells that others cover.
        for r in 0..rows.len() {
            for col in 0..ncols {
                let (cs, rs) = (
                    rows[r].1[col].colspan as usize,
                    rows[r].1[col].rowspan as usize,
                );
                if rows[r].1[col].merged_across || rows[r].1[col].merged_down {
                    continue;
                }
                for dr in 0..rs {
                    for dc in 0..cs {
                        if (dr, dc) == (0, 0) || r + dr >= rows.len() || col + dc >= ncols {
                            continue;
                        }
                        let covered = &mut rows[r + dr].1[col + dc];
                        covered.merged_across = dc > 0;
                        covered.merged_down = dr > 0;
                        covered.colspan = if dr > 0 && dc == 0 { cs as u32 } else { 1 };
                        covered.rowspan = 1;
                    }
                }
            }
        }

        // Where two rows meet, PowerPoint shows what the upper one says: it
        // has to know of a line above the lower one.
        for r in 1..rows.len() {
            for col in 0..ncols {
                let cell = &rows[r].1[col];
                let line = cell.borders[2].clone();
                let real = line
                    .as_ref()
                    .is_some_and(|l| !matches!(l.fill, None | Some(Fill::None)));
                if !real || cell.merged_across || cell.merged_down {
                    continue;
                }
                for c in col..(col + cell.colspan as usize).min(ncols) {
                    rows[r - 1].1[c].borders[3].clone_from(&line);
                    // The upper cell may begin further up or to the left.
                    let (mut up, mut left) = (r - 1, c);
                    while rows[up].1[left].merged_across && left > 0 {
                        left -= 1;
                    }
                    while rows[up].1[left].merged_down && up > 0 {
                        up -= 1;
                    }
                    rows[up].1[left].borders[3].clone_from(&line);
                }
            }
        }

        // Row heights by the text; smaller text if the table is too high.
        let min_row = 30.0 * s;
        let fonts = self.fonts.clone();
        let measure_rows = |rows: &mut Vec<(f64, Vec<TableCell>)>| -> f64 {
            let mut total = 0.0;
            for row in rows.iter_mut() {
                let mut h: f64 = min_row;
                for (col, cell) in row.1.iter().enumerate() {
                    if cell.merged_across || cell.merged_down || cell.rowspan > 1 {
                        continue;
                    }
                    let w: f64 = columns[col..(col + cell.colspan as usize).min(ncols)]
                        .iter()
                        .sum();
                    let inner = (w - cell.text.insets[0] - cell.text.insets[2]).max(1.0);
                    h = h.max(
                        measure(&cell.text, inner, &fonts).height
                            + cell.text.insets[1]
                            + cell.text.insets[3],
                    );
                }
                row.0 = h;
                total += h;
            }
            total
        };
        let mut total = measure_rows(&mut rows);
        if total > max_height + 0.5 {
            let original = rows.clone();
            for step in [0.9, 0.8, 0.7, MIN_SCALE] {
                rows.clone_from(&original);
                for row in &mut rows {
                    for cell in &mut row.1 {
                        cell.text.scale(step);
                        cell.text.insets[1] *= step;
                        cell.text.insets[3] *= step;
                    }
                }
                let saved = min_row;
                let _ = saved;
                total = measure_rows(&mut rows);
                if total <= max_height + 0.5 {
                    break;
                }
            }
            if total > max_height + 0.5 {
                self.warn(
                    path,
                    format!("the table needs {total:.0} points of height but has {max_height:.0}"),
                    Some("use fewer rows or shorter text, or split the table over several slides"),
                );
            }
        }
        Some(TableShape {
            columns,
            rows,
            header: !t.header.is_empty(),
            footer: !t.footer.is_empty(),
            ph: None,
        })
    }

    /// The height a table needs at a width.
    pub(crate) fn table_height(&mut self, t: &TableEl, width: f64) -> f64 {
        let table = self
            .trial(|b| b.build_table(t, width, f64::INFINITY, Color::scheme(SchemeColor::Tx1), ""));
        table.map_or(60.0, |t| t.rows.iter().map(|r| r.0).sum())
    }

    pub(crate) fn table(
        &mut self,
        t: &TableEl,
        frame: Rect,
        ink: Color,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let Some(mut table) = self.build_table(t, frame.w, frame.h, ink, path) else {
            return;
        };
        table.ph = ph;
        let mut height: f64 = table.rows.iter().map(|r| r.0).sum();
        // A height it is given is shared among the rows.
        if t.place.height.is_some() && height > 0.0 && height < frame.h {
            for row in &mut table.rows {
                row.0 *= frame.h / height;
            }
            height = frame.h;
        }
        let mut shape = Shape::new(
            "Table",
            Rect::new(frame.x, frame.y, frame.w, height),
            ShapeKind::Table(table),
        );
        shape.finish = self.finish(
            &crate::values::Finish {
                shadow: t.shadow.clone(),
                reflection: t.reflection.clone(),
                ..crate::values::Finish::default()
            },
            shape.frame,
            path,
        );
        shape.path = path.to_owned();
        // A table is never decoration: an empty description is none.
        shape.alt = self
            .described(t.alt.as_deref(), path)
            .filter(|a| !a.is_empty());
        if let Some(n) = t
            .place
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
        out.push(shape);
    }

    // ----- charts -----

    pub(crate) fn axis(
        &mut self,
        spec: &AxisSpec,
        default_grid: bool,
        line: bool,
        format: Option<&String>,
        path: &str,
    ) -> c::Axis {
        let number_format = spec.format.as_ref().or(format).cloned();
        if let Some(f) = &number_format
            && !is_number_format(f)
        {
            self.error(
                &format!("{path}/format"),
                format!("\"{f}\" is not a number format"),
                Some("for example \"#,##0\", \"0.0\" or \"0%\""),
            );
        }
        if let Some(b) = spec.log
            && !(2.0..=1000.0).contains(&b)
        {
            self.error(
                &format!("{path}/log"),
                "the base of a logarithmic scale is 2 to 1000",
                None,
            );
        }
        if let (Some(a), Some(b)) = (spec.min, spec.max)
            && a >= b
        {
            self.error(path, "\"min\" must be smaller than \"max\"", None);
        }
        c::Axis {
            title: spec.title.clone().filter(|t| !t.trim().is_empty()),
            min: spec.min,
            max: spec.max,
            major_unit: spec.step.filter(|s| *s > 0.0),
            number_format: number_format.filter(|f| is_number_format(f)),
            gridlines: spec.gridlines.unwrap_or(default_grid),
            hidden: spec.hidden.unwrap_or(false),
            reversed: spec.reversed,
            log_base: spec.log,
            line,
        }
    }

    fn labels(
        &mut self,
        spec: &LabelSpec,
        kind: PlotKind,
        format: Option<&String>,
        path: &str,
    ) -> c::DataLabels {
        let number_format = spec.format.as_ref().or(format).cloned();
        if let Some(f) = &number_format
            && !is_number_format(f)
        {
            self.error(
                &format!("{path}/format"),
                format!("\"{f}\" is not a number format"),
                None,
            );
        }
        let round = matches!(kind, PlotKind::Pie | PlotKind::Doughnut { .. });
        let position = match spec.position {
            LabelPos::Auto => round.then_some("bestFit"),
            LabelPos::Outside => Some("outEnd"),
            LabelPos::Inside => Some("inEnd"),
            LabelPos::Center => Some("ctr"),
            LabelPos::Above => Some("t"),
            LabelPos::Below => Some("b"),
        };
        c::DataLabels {
            value: spec.value && !(round && spec.percent),
            category: spec.category,
            percent: spec.percent && round,
            series_name: false,
            position,
            number_format: number_format.filter(|f| is_number_format(f)),
            text: None,
        }
    }

    /// Gives each slice of a pie its own label: in a slice that has room for
    /// it, light or dark, whichever reads better there; beside the others, in
    /// the colour of other text.
    fn label_slices(
        &self,
        e: &ChartEl,
        plot: &mut c::Plot,
        labels: &mut c::DataLabels,
        categories: &[String],
        frame: Rect,
        style: &c::ChartStyle,
    ) {
        let bold = kheru_ooxml::text::RunProps {
            bold: Some(true),
            ..style.text.clone()
        };
        labels.text = Some(bold);
        let free = labels.position == Some("bestFit");
        if free {
            labels.position = Some("outEnd");
        }
        // About as large as the pie is drawn, with a title and a legend.
        let (mut wide, mut high) = (frame.w, frame.h);
        if e.title.is_some() {
            high -= 30.0;
        }
        if e.legend != LegendPos::None && !e.labels.0.as_ref().is_some_and(|l| l.category) {
            wide *= 0.75;
        }
        let full = wide.min(high).max(10.0) * 0.4;
        let size = style.text.size.map_or(12.0, |s| f64::from(s) / 100.0);
        let fonts = self.design.fonts();
        let family = fonts.family(&crate::text::FontRef::Body);
        let width = |t: &str| -> f64 {
            t.chars()
                .map(|c| crate::text::char_width(family, true, c) * size)
                .sum()
        };
        let back = self.design.rgb(&Color::scheme(SchemeColor::Bg1));
        let (light, dark) = ([255, 255, 255], [17, 24, 39]);
        let is_pie = matches!(plot.kind, PlotKind::Pie);
        // Of a pie only the first series is seen, of a ring all are.
        for series in plot
            .series
            .iter_mut()
            .take(if is_pie { 1 } else { usize::MAX })
        {
            let total: f64 = series.values.iter().flatten().map(|v| v.abs()).sum();
            let mut at = -90.0;
            let mut each = Vec::new();
            for (i, value) in series.values.iter().enumerate() {
                let part = value.map_or(0.0, |v| v.abs() / total.max(f64::MIN_POSITIVE));
                let swing = part * 360.0;
                let mid = at + swing / 2.0;
                at += swing;
                if free {
                    let mut lines = Vec::new();
                    if labels.category {
                        lines.push(width(categories.get(i).map_or("", String::as_str)));
                    }
                    if labels.value || labels.percent {
                        let format = labels.number_format.as_deref();
                        let text = if labels.percent {
                            kheru_view::number_text(part, format.unwrap_or("0%"), "en")
                        } else {
                            let format = format.unwrap_or("General");
                            kheru_view::number_text(value.unwrap_or(0.0), format, "en")
                        };
                        lines.push(width(&text));
                    }
                    let widest = lines.iter().copied().fold(0.0, f64::max) + 4.0;
                    let tall = lines.len() as f64 * size * 1.2;
                    if is_pie && !kheru_view::slice_holds(full, mid, swing, widest, tall) {
                        // Beside the narrowest ones PowerPoint makes room itself,
                        // with a line that leads there.
                        each.push(c::PointLabel {
                            position: (part <= 0.06).then_some("bestFit"),
                            ..c::PointLabel::default()
                        });
                        continue;
                    }
                }
                let own = series.point_colors.get(i).copied().flatten();
                let on = own.unwrap_or(style.palette[i % style.palette.len()]);
                let on = self.design.rgb_over(&on, back);
                let better = kheru_ooxml::color::contrast(light, on)
                    >= kheru_ooxml::color::contrast(dark, on);
                let [r, g, b] = if better { light } else { dark };
                each.push(c::PointLabel {
                    look: Some(kheru_ooxml::text::RunProps {
                        fill: Some(Fill::Solid(Color::rgb(r, g, b))),
                        ..kheru_ooxml::text::RunProps::default()
                    }),
                    position: free.then_some("inEnd"),
                    ..c::PointLabel::default()
                });
            }
            series.point_labels = each;
            series.labels.get_or_insert_with(|| labels.clone());
        }
    }

    fn plot_kind(&self, kind: ChartKind, e: &ChartEl, points: usize) -> PlotKind {
        let grouping = match e.stacking {
            Stacking::None => c::Grouping::Standard,
            Stacking::Stacked => c::Grouping::Stacked,
            Stacking::Percent => c::Grouping::PercentStacked,
        };
        let markers = e.markers.unwrap_or(points <= 12);
        match kind {
            ChartKind::Column
            | ChartKind::Bar
            | ChartKind::Waterfall
            | ChartKind::Funnel
            | ChartKind::Histogram
            | ChartKind::BoxPlot
            | ChartKind::Pareto
            | ChartKind::Sunburst
            | ChartKind::Treemap => PlotKind::Bar {
                horizontal: kind == ChartKind::Bar,
                grouping,
                gap_width: e.gap.unwrap_or(60).min(500),
            },
            ChartKind::Line => PlotKind::Line {
                grouping,
                smooth: e.smooth,
                markers,
            },
            ChartKind::Area => PlotKind::Area { grouping },
            ChartKind::Pie => PlotKind::Pie,
            ChartKind::Doughnut => PlotKind::Doughnut {
                hole: e.hole.unwrap_or(62).clamp(10, 90),
            },
            ChartKind::Scatter => PlotKind::Scatter {
                lines: false,
                smooth: e.smooth,
                markers: true,
            },
            ChartKind::Bubble => PlotKind::Bubble,
            ChartKind::Radar => PlotKind::Radar {
                filled: e.filled,
                markers,
            },
        }
    }

    pub(crate) fn chart(
        &mut self,
        e: &ChartEl,
        frame: Rect,
        ink: Color,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        if matches!(e.kind, ChartKind::Sunburst | ChartKind::Treemap) {
            return self.tree(e, (frame, ink), &crate::tree::Kept::default(), path, out);
        }
        if !e.tree.is_empty() {
            self.error(
                &format!("{path}/tree"),
                format!(
                    "a {} chart takes \"series\", not \"tree\"",
                    e.kind.as_str().replace('_', " ")
                ),
                Some("set \"kind\" to \"sunburst\" or \"treemap\""),
            );
            return;
        }
        if e.series.is_empty() {
            self.error(
                &format!("{path}/series"),
                "the chart has no series",
                Some("\"series\" is a list such as [{\"name\": \"Sales\", \"values\": [3, 5]}]"),
            );
            return;
        }
        let xy = matches!(e.kind, ChartKind::Scatter | ChartKind::Bubble);
        let round = matches!(e.kind, ChartKind::Pie | ChartKind::Doughnut);
        let boxes = e.kind == ChartKind::BoxPlot;
        let long = |s: &crate::model::SeriesSpec| {
            if boxes {
                s.samples.len()
            } else {
                s.values.len()
            }
        };
        let (word, idle) = idle_words(e);
        self.unused(&word, path, &idle);
        let points = e.series.iter().map(long).max().unwrap_or(0);
        if points == 0 {
            let (problem, hint) = if boxes {
                (
                    "the series have no samples",
                    Some("\"samples\" holds one list of numbers per category"),
                )
            } else {
                ("the series have no values", None)
            };
            self.error(&format!("{path}/series"), problem, hint);
            return;
        }
        // Every series is written out to the length of the longest one.
        let all = if boxes {
            let of = |s: &crate::model::SeriesSpec| s.samples.iter().map(|l| l.len().max(1)).sum();
            e.series.iter().map(of).fold(0usize, usize::saturating_add)
        } else {
            points.saturating_mul(e.series.len())
        };
        if all > self.limits.max_chart_points || e.series.len() > self.limits.max_chart_series {
            self.error(
                path,
                format!(
                    "a chart has up to {} series and up to {} values in all",
                    self.limits.max_chart_series, self.limits.max_chart_points
                ),
                None,
            );
            return;
        }
        self.chart_points = self.chart_points.saturating_add(all);
        if self.chart_points > self.limits.max_total_chart_points {
            self.stop(
                path,
                format!(
                    "all charts together have more than {} values",
                    self.limits.max_total_chart_points
                ),
            );
            return;
        }
        let long = |t: &str| t.chars().count() > self.limits.max_chart_label_chars;
        if e.categories.iter().any(|c| long(c)) || e.series.iter().any(|s| long(&s.name)) {
            self.error(
                path,
                format!(
                    "the name of a category or a series has up to {} characters",
                    self.limits.max_chart_label_chars
                ),
                None,
            );
            return;
        }
        for (i, s) in e.series.iter().enumerate() {
            if !boxes && s.values.is_empty() {
                self.error(
                    &format!("{path}/series/{i}"),
                    "the series has no values",
                    None,
                );
            }
            let unused = if boxes {
                (
                    "values",
                    !s.values.is_empty(),
                    "a box plot takes \"samples\"",
                )
            } else {
                (
                    "samples",
                    !s.samples.is_empty(),
                    "only a box plot takes \"samples\"",
                )
            };
            if unused.1 {
                self.warn(&format!("{path}/series/{i}/{}", unused.0), unused.2, None);
            }
        }
        if e.kind == ChartKind::Histogram {
            return self.histogram(e, (frame, ink), path, ph, out);
        }
        for (key, given) in [
            ("bins", e.bins.is_some()),
            ("bin_width", e.bin_width.is_some()),
        ] {
            if given {
                self.warn(
                    &format!("{path}/{key}"),
                    format!("\"{key}\" is only used by a histogram"),
                    None,
                );
            }
        }
        let mut categories = e.categories.clone();
        if !xy {
            if categories.len() > points {
                self.warn(
                    &format!("{path}/categories"),
                    format!(
                        "there are {} categories but the longest series has {points} values; the rest is left out",
                        categories.len()
                    ),
                    None,
                );
                categories.truncate(points);
            }
            for i in categories.len()..points {
                categories.push((i + 1).to_string());
            }
        }

        if matches!(e.kind, ChartKind::Waterfall | ChartKind::Funnel) {
            return self.bridge(e, categories, (frame, ink), path, ph, out);
        }
        if e.kind == ChartKind::Pareto {
            return self.pareto(e, categories, (frame, ink), path, ph, out);
        }
        if boxes {
            return self.boxes(e, categories, (frame, ink), path, ph, out);
        }
        if !e.totals.is_empty() {
            self.warn(
                &format!("{path}/totals"),
                "\"totals\" is only used by a waterfall",
                None,
            );
        }

        // Series that ask for another kind or axis form plots of their own.
        let base_kind = self.plot_kind(e.kind, e, points);
        let mut plots: Vec<Plot> = Vec::new();
        let value_format = e.format.as_ref();
        for (i, s) in e.series.iter().enumerate() {
            let sp = format!("{path}/series/{i}");
            let kind = match s.kind {
                Some(k) if k != e.kind => {
                    let combinable = |k: ChartKind| {
                        matches!(k, ChartKind::Column | ChartKind::Line | ChartKind::Area)
                    };
                    if !combinable(k) || !combinable(e.kind) {
                        self.error(
                            &format!("{sp}/kind"),
                            "only column, line and area can be combined in one chart",
                            None,
                        );
                        base_kind
                    } else {
                        // A line over stacked columns is not stacked itself.
                        match self.plot_kind(k, e, points) {
                            PlotKind::Line {
                                smooth, markers, ..
                            } => PlotKind::Line {
                                grouping: c::Grouping::Standard,
                                smooth,
                                markers,
                            },
                            other => other,
                        }
                    }
                }
                _ => base_kind,
            };
            let secondary = s.axis == AxisChoice::Secondary;
            if secondary && (xy || round || matches!(e.kind, ChartKind::Radar | ChartKind::Bar)) {
                self.error(
                    &format!("{sp}/axis"),
                    "this kind of chart has no secondary axis",
                    None,
                );
            }
            if xy && s.x.len() != s.values.len() {
                self.error(
                    &sp,
                    "a series of a scatter or bubble chart needs as many \"x\" as \"values\"",
                    None,
                );
            }
            if e.kind == ChartKind::Bubble && s.sizes.len() != s.values.len() {
                self.error(
                    &sp,
                    "a series of a bubble chart needs as many \"sizes\" as \"values\"",
                    None,
                );
            }
            let labels = s.labels.as_ref().map(|l| match &l.0 {
                Some(spec) => self.labels(spec, kind, value_format, &format!("{sp}/labels")),
                None => c::DataLabels::default(),
            });
            let name = if s.name.trim().is_empty() {
                format!("Series {}", i + 1)
            } else {
                s.name.clone()
            };
            let series = c::Series {
                name,
                values: s.values.clone(),
                x_values: s.x.clone(),
                sizes: s.sizes.clone(),
                color: s.color.map(|p| p.0),
                point_colors: s.colors.iter().map(|p| p.map(|p| p.0)).collect(),
                line_width: None,
                dash: s.dash.map(crate::values::Dash::preset),
                labels,
                trendline: s.trendline.map(|t| match t {
                    Trend::Linear => "linear",
                    Trend::Exponential => "exp",
                    Trend::Logarithmic => "log",
                    Trend::MovingAverage => "movingAvg",
                }),
                effects: self.chart_effects(&s.finish, frame, &sp),
                ..c::Series::default()
            };
            let secondary = secondary && !(xy || round);
            match plots
                .iter_mut()
                .find(|p| p.kind == kind && p.secondary == secondary)
            {
                Some(p) => p.series.push(series),
                None => plots.push(Plot {
                    kind,
                    series: vec![series],
                    secondary,
                    labels: None,
                }),
            }
        }
        if !plots.iter().any(|p| !p.secondary) {
            self.error(
                &format!("{path}/series"),
                "at least one series must use the primary axis",
                None,
            );
            return;
        }
        // Bars lie behind lines.
        plots.sort_by_key(|p| match p.kind {
            PlotKind::Area { .. } => 0,
            PlotKind::Bar { .. } => 1,
            _ => 2,
        });
        if e.kind == ChartKind::Radar && e.filled && e.markers == Some(true) {
            self.warn(
                &format!("{path}/markers"),
                "a filled radar chart shows no markers",
                Some("leave out \"filled\" to see the markers"),
            );
        }
        if e.kind == ChartKind::Pie && e.series.len() > 1 {
            self.warn(
                &format!("{path}/series"),
                "a pie shows one series; the others are in the data but not drawn",
                Some("use a column chart to compare several series"),
            );
        }
        let mut style = self.chart_style(ink);
        style.text.lang.clone_from(&self.lang);
        if round {
            let most = plots.iter().flat_map(|p| &p.series).map(|s| s.values.len());
            style.palette = self.design.slices(most.max().unwrap_or(1));
            // Slices that are picked out look alike: beside the greys of the
            // others, the palest shade would not be seen as one of them.
            let wanted: std::collections::BTreeSet<&str> =
                e.highlight.0.iter().map(|h| h.trim()).collect();
            let picked = categories
                .iter()
                .filter(|c| wanted.contains(c.trim()))
                .count();
            if picked > 0 && picked < categories.len() {
                let own = self.design.picked();
                style.palette = vec![own; style.palette.len()];
            }
        }
        if !e.colors.is_empty() {
            style.palette = e.colors.iter().map(|p| p.0).collect();
        }
        self.highlight(e, &categories, &mut plots, &style.palette, ink, path);
        if let Some(spec) = &e.labels.0 {
            for p in &mut plots {
                let mut labels = self.labels(spec, p.kind, value_format, &format!("{path}/labels"));
                if round && spec.position != LabelPos::Outside && !style.palette.is_empty() {
                    self.label_slices(e, p, &mut labels, &categories, frame, &style);
                }
                p.labels = Some(labels);
            }
        }
        // Labels inside bars are light or dark, whichever reads better on
        // the bar they sit on.
        let back = self.design.rgb(&Color::scheme(SchemeColor::Bg1));
        let mut index = 0;
        for p in &mut plots {
            for series in &mut p.series {
                let fill = series.color.or_else(|| {
                    style
                        .palette
                        .get(index % style.palette.len().max(1))
                        .copied()
                });
                index += 1;
                let inside = |l: &c::DataLabels| {
                    matches!(l.position, Some("ctr" | "inEnd")) && l.text.is_none()
                };
                let labels = series.labels.clone().or_else(|| p.labels.clone());
                if let (PlotKind::Bar { .. }, Some(mut labels), Some(fill)) = (p.kind, labels, fill)
                    && inside(&labels)
                {
                    let readable = |fill: &Color| {
                        let on = self.design.rgb_over(fill, back);
                        let (light, dark) = ([255, 255, 255], [17, 24, 39]);
                        let [r, g, b] = if kheru_ooxml::color::contrast(light, on)
                            >= kheru_ooxml::color::contrast(dark, on)
                        {
                            light
                        } else {
                            dark
                        };
                        Some(Fill::Solid(Color::rgb(r, g, b)))
                    };
                    let mut text = style.text.clone();
                    text.fill = readable(&fill);
                    labels.text = Some(text);
                    // Bars with a colour of their own decide for themselves.
                    if series.point_colors.iter().any(Option::is_some) {
                        let each = series.point_colors.iter().map(|own| c::PointLabel {
                            look: own.as_ref().map(|own| kheru_ooxml::text::RunProps {
                                fill: readable(own),
                                ..kheru_ooxml::text::RunProps::default()
                            }),
                            ..c::PointLabel::default()
                        });
                        series.point_labels = each.collect();
                    }
                    series.labels = Some(labels);
                }
            }
        }

        let named = self.name_lines(e, &mut plots, &style.palette, frame, path);
        let legend = match e.legend {
            LegendPos::None => None,
            _ if named.is_some() => None,
            LegendPos::Auto | LegendPos::Direct => {
                if round {
                    Some("r")
                } else if e.series.len() > 1 {
                    Some("b")
                } else {
                    None
                }
            }
            LegendPos::Bottom => Some("b"),
            LegendPos::Top => Some("t"),
            LegendPos::Left => Some("l"),
            LegendPos::Right => Some("r"),
        };
        let horizontal = e.kind == ChartKind::Bar;
        // Axes are named as they are seen: lying bars have their values
        // along the x axis.
        let (cat_spec, cat_key, val_spec, val_key) = if horizontal {
            (&e.y_axis, "y_axis", &e.x_axis, "x_axis")
        } else {
            (&e.x_axis, "x_axis", &e.y_axis, "y_axis")
        };
        let mut chart = Chart {
            title: e.title.clone().filter(|t| !t.trim().is_empty()),
            categories,
            plots,
            legend: legend.map(|position| c::Legend {
                position,
                overlay: false,
            }),
            category_axis: self.axis(
                cat_spec,
                xy,
                !horizontal || xy,
                if xy { value_format } else { None },
                &format!("{path}/{cat_key}"),
            ),
            value_axis: self.axis(
                val_spec,
                true,
                false,
                value_format,
                &format!("{path}/{val_key}"),
            ),
            secondary_axis: self.axis(&e.y2_axis, false, false, None, &format!("{path}/y2_axis")),
            source: Vec::new(),
            plot_area: named,
            style,
        };
        // Bars that all say their value need no axis to read it from. Where
        // the axis is cut off or runs the other way, it has to be seen.
        let spoken = matches!(&chart.plots[..], [p] if p.series.len() == 1
            && matches!(p.kind, PlotKind::Bar { .. })
            && p.series[0].labels.as_ref().or(p.labels.as_ref()).is_some_and(|l| l.value));
        let unsaid = AxisSpec {
            format: val_spec.format.clone(),
            ..AxisSpec::default()
        };
        if spoken && *val_spec == unsaid {
            chart.value_axis.hidden = true;
            chart.value_axis.gridlines = false;
        }
        // Bars and areas show a value by their length, so they start at
        // zero unless the author says otherwise: PowerPoint would cut them
        // off where the values lie close together, and small differences
        // would look large.
        if matches!(e.kind, ChartKind::Column | ChartKind::Bar | ChartKind::Area)
            && chart.value_axis.log_base.is_none()
        {
            // Only what is measured on this axis counts: not a series on
            // the second axis.
            let mut values = e
                .series
                .iter()
                .filter(|s| s.axis != AxisChoice::Secondary)
                .flat_map(|s| s.values.iter().flatten())
                .filter(|v| v.is_finite());
            let first = values.next().copied();
            if let Some(first) = first {
                let (low, high) = values.fold((first, first), |(l, h), v| (l.min(*v), h.max(*v)));
                // The author's own end of the axis is kept, and zero is
                // only set where it leaves a range.
                let axis = &mut chart.value_axis;
                if low >= 0.0 && axis.min.is_none() && axis.max.is_none_or(|m| m > 0.0) {
                    axis.min = Some(0.0);
                } else if high <= 0.0 && axis.max.is_none() && axis.min.is_none_or(|m| m < 0.0) {
                    axis.max = Some(0.0);
                }
            }
        }
        self.finish_chart(e, chart, frame, path, ph, out);
    }

    /// A colour for what is not the point: grey, in the tint of the text.
    /// `step` tells several of them apart.
    pub(crate) fn aside(&self, ink: Color, step: usize) -> Color {
        let away = 0.30 + 0.13 * (step % 3) as f64;
        let back = self.ground_rgb();
        let dark = self.design.rgb(&ink);
        // Mixed, not see-through: grid lines must not shine through bars.
        let mix = |a: u8, b: u8| (f64::from(a) * away + f64::from(b) * (1.0 - away)).round() as u8;
        Color::rgb(
            mix(dark[0], back[0]),
            mix(dark[1], back[1]),
            mix(dark[2], back[2]),
        )
    }

    /// The colour behind the slide being laid out, as far as it is one.
    pub(crate) fn ground_rgb(&self) -> kheru_ooxml::color::Rgb {
        self.ground
            .unwrap_or_else(|| self.design.rgb(&Color::scheme(SchemeColor::Bg1)))
    }

    /// Leaves the colours to the series or categories the chart is about and
    /// makes the others grey. Colours the author gave stay.
    fn highlight(
        &mut self,
        e: &ChartEl,
        categories: &[String],
        plots: &mut [Plot],
        palette: &[Color],
        ink: Color,
        path: &str,
    ) {
        let wanted: HashSet<&str> = e
            .highlight
            .0
            .iter()
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
            .collect();
        if wanted.is_empty() || palette.is_empty() {
            return;
        }
        let at = format!("{path}/highlight");
        let names: Vec<String> = plots
            .iter()
            .flat_map(|p| &p.series)
            .map(|s| s.name.trim().to_owned())
            .collect();
        let known = names
            .iter()
            .map(String::as_str)
            .chain(categories.iter().map(|c| c.trim()));
        let all: HashSet<&str> = known.clone().collect();
        let mut missing = 0;
        for name in &wanted {
            if !all.contains(name) {
                missing += 1;
                let short: String = name.chars().take(80).collect();
                self.warn(
                    &at,
                    format!("the chart has no series and no category \"{short}\""),
                    // To look for a name like it takes a while.
                    (missing <= 5)
                        .then(|| crate::decode::closest(name, known.clone()))
                        .flatten()
                        .map(|c| format!("did you mean \"{c}\"?"))
                        .as_deref(),
                );
            }
        }
        let by_series = names.iter().any(|n| wanted.contains(n.as_str()));
        let chosen: Vec<bool> = categories
            .iter()
            .map(|c| wanted.contains(c.trim()))
            .collect();
        let by_category = chosen.contains(&true);
        if !by_series && !by_category {
            return;
        }
        let pointwise = |kind: PlotKind| kind.is_round() || matches!(kind, PlotKind::Bar { .. });
        if !by_series && !plots.iter().any(|p| pointwise(p.kind)) {
            self.warn(
                &at,
                "only bars and slices can be highlighted one by one; the chart keeps its colours",
                Some("name a series instead"),
            );
            return;
        }
        let (mut index, mut weak) = (0, 0);
        for plot in plots {
            // The points of a line have no colour of their own.
            let pointwise = pointwise(plot.kind);
            for s in &mut plot.series {
                // Each keeps the colour it has when nothing is highlighted.
                let usual = palette[index % palette.len()];
                index += 1;
                let aside = if by_series {
                    !wanted.contains(s.name.trim())
                } else {
                    !pointwise
                };
                if aside {
                    s.color = s.color.or_else(|| Some(self.aside(ink, weak)));
                    weak += 1;
                    continue;
                }
                let own = s.color.unwrap_or(usual);
                if !plot.kind.is_round() {
                    s.color = Some(own);
                }
                if by_category && pointwise {
                    s.point_colors.resize(categories.len(), None);
                    for (k, (point, chosen)) in s.point_colors.iter_mut().zip(&chosen).enumerate() {
                        let usual = if *chosen && plot.kind.is_round() {
                            palette[k % palette.len()]
                        } else if *chosen {
                            own
                        } else {
                            self.aside(ink, 0)
                        };
                        *point = point.or(Some(usual));
                    }
                }
            }
        }
    }

    /// Writes the names of lines at their ends instead of a legend, where
    /// that is asked for, or where it is not said and they keep apart.
    /// Returns the part of the chart that is left for the plot.
    fn name_lines(
        &mut self,
        e: &ChartEl,
        plots: &mut [Plot],
        palette: &[Color],
        frame: Rect,
        path: &str,
    ) -> Option<[f64; 4]> {
        let asked = e.legend == LegendPos::Direct;
        if !asked && e.legend != LegendPos::Auto {
            return None;
        }
        let at = format!("{path}/legend");
        let lines = match plots {
            [p] if matches!(p.kind, PlotKind::Line { .. }) && !p.secondary => p,
            _ => {
                if asked {
                    self.warn(
                        &at,
                        "only the lines of a line chart with one axis can carry their names; the chart has a legend",
                        None,
                    );
                }
                return None;
            }
        };
        let ends: Vec<Option<usize>> = lines
            .series
            .iter()
            .map(|s| s.values.iter().rposition(Option::is_some))
            .collect();
        let above = if e.title.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            (30.0 * self.scale() / frame.h.max(1.0)).min(0.3)
        } else {
            0.01
        };
        // The titles of the axes stand outside of the plot.
        let side = |title: &Option<String>, whole: f64| {
            if title.as_deref().is_some_and(|t| !t.trim().is_empty()) {
                (22.0 * self.scale() / whole.max(1.0)).min(0.2)
            } else {
                0.0
            }
        };
        let (left, below) = (
            side(&e.y_axis.title, frame.w),
            side(&e.x_axis.title, frame.h),
        );
        if !asked {
            let last = lines.series.iter().map(|s| s.values.len()).max()?;
            let plain = (2..=5).contains(&lines.series.len())
                && lines.labels.is_none()
                && lines
                    .series
                    .iter()
                    .all(|s| s.labels.is_none() && s.trendline.is_none())
                && ends.iter().all(|e| *e == Some(last - 1));
            if !plain {
                return None;
            }
        }
        // The names of the categories stand below.
        let tall = frame.h * (1.0 - above - below - 0.01) - 24.0 * self.scale();
        let apart = self.ends_keep_apart(lines, &ends, &e.y_axis, tall);
        if !asked && !apart {
            return None;
        }
        let size = self.pt(12.0);
        let mut widest = 0.0_f64;
        for s in &lines.series {
            let name = Inline::plain(&s.name);
            let para = self.trial(|b| {
                b.line(
                    &name,
                    size,
                    true,
                    Color::scheme(SchemeColor::Tx1),
                    Align::Left,
                    path,
                )
            });
            let probe = Text {
                paras: vec![para],
                insets: [0.0; 4],
                ..Text::empty()
            };
            widest = widest.max(natural_width(&probe, &self.fonts) * 1.06);
        }
        let room = (widest + 14.0 * self.scale()) / frame.w.max(1.0);
        if room > 0.35 {
            if asked {
                self.warn(
                    &at,
                    "the names are too long to stand at the ends of the lines; the chart has a legend",
                    Some("use shorter names or make the chart wider"),
                );
            }
            return None;
        }
        if !apart {
            self.warn(
                &at,
                "lines end close to each other, so their names may run into each other",
                Some("make the chart taller, show fewer lines, or use a legend"),
            );
        }
        for (i, _) in ends.iter().enumerate().filter(|(_, end)| end.is_none()) {
            self.warn(
                &format!("{path}/series/{i}"),
                "the series has no values, so its name is not shown either",
                None,
            );
        }
        let back = self.ground_rgb();
        for (i, (s, end)) in lines.series.iter_mut().zip(ends).enumerate() {
            let Some(end) = end else { continue };
            let color = s.color.unwrap_or(palette[i % palette.len().max(1)]);
            // Small words need more contrast than a line does.
            let seen = self.design.rgb_over(&color, back);
            let light = kheru_ooxml::color::contrast([255; 3], back)
                > kheru_ooxml::color::contrast([0; 3], back);
            let mut strong = seen;
            for _ in 0..20 {
                if kheru_ooxml::color::contrast(strong, back) >= 4.6 {
                    break;
                }
                let toward = if light { 255.0 } else { 0.0 };
                strong = strong.map(|v| (f64::from(v) * 0.92 + toward * 0.08).round() as u8);
            }
            let color = if strong == seen {
                color
            } else {
                Color::rgb(strong[0], strong[1], strong[2])
            };
            s.point_labels.resize(end + 1, c::PointLabel::default());
            s.point_labels[end] = c::PointLabel {
                series_name: true,
                look: Some(kheru_ooxml::text::RunProps {
                    bold: Some(true),
                    fill: Some(Fill::Solid(color)),
                    ..kheru_ooxml::text::RunProps::default()
                }),
                ..c::PointLabel::default()
            };
            if s.labels.is_none() {
                s.labels.clone_from(&lines.labels);
            }
        }
        Some([left, above, 1.0 - left - room, 1.0 - above - below - 0.01])
    }

    /// Whether the lines of a chart end so far apart that their names do
    /// not run into each other, on a plot that is so many points high. `ends`
    /// says where the last value of each is.
    fn ends_keep_apart(
        &self,
        plot: &Plot,
        ends: &[Option<usize>],
        axis: &AxisSpec,
        tall: f64,
    ) -> bool {
        let place = |v: f64| match axis.log {
            Some(base) if v > 0.0 && base > 1.0 => v.ln() / base.ln(),
            _ => v,
        };
        let all = plot
            .series
            .iter()
            .flat_map(|s| s.values.iter().flatten().copied())
            .filter(|v| v.is_finite());
        let (mut low, mut high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(v), h.max(v))
        });
        // PowerPoint starts an axis at zero unless the values lie close
        // together, and leaves a little room at the other end.
        let close = (high - low) * 6.0 <= high.abs().max(low.abs());
        if axis.log.is_none() && !close {
            (low, high) = (low.min(0.0), high.max(0.0));
        }
        let spare = if axis.min.is_some() && axis.max.is_some() {
            1.0
        } else {
            1.2
        };
        let range = (place(axis.max.unwrap_or(high)) - place(axis.min.unwrap_or(low))) * spare;
        let stacked = !matches!(
            plot.kind,
            PlotKind::Line {
                grouping: c::Grouping::Standard,
                ..
            }
        );
        if !(range > 0.0 && range.is_finite()) || stacked {
            return false;
        }
        let mut heights: Vec<(usize, f64)> = plot
            .series
            .iter()
            .zip(ends)
            .filter_map(|(s, end)| Some((((*end)?), place(s.values[(*end)?]?))))
            .collect();
        heights.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let line = 17.0 * self.scale();
        heights
            .windows(2)
            .all(|w| w[0].0 != w[1].0 || (w[1].1 - w[0].1) / range * tall >= line)
    }

    /// The look of a chart. Its small text is a little paler than other text,
    /// but only where that reads well: not on a background of a template,
    /// which may have many colours.
    pub(crate) fn chart_style(&self, ink: Color) -> c::ChartStyle {
        let mut style = self.design.chart_style(ink);
        if self.design.layouts.iter().any(|l| l.part.is_some()) {
            style.text.fill = Some(Fill::Solid(ink));
        }
        style
    }

    /// Makes a shape of a chart.
    /// The effects of what a chart draws. Nothing of it can be turned.
    fn chart_effects(
        &mut self,
        finish: &crate::values::ChartFinish,
        frame: Rect,
        path: &str,
    ) -> Option<kheru_ooxml::drawing::Effects> {
        let effects = self.finish(
            &crate::values::Finish {
                shadow: finish.shadow.clone(),
                glow: finish.glow.clone(),
                soft_edge: finish.soft_edge,
                three_d: finish.three_d.clone(),
                reflection: None,
            },
            frame,
            path,
        )?;
        if effects.space.is_some_and(|s| s.turned() || s.depth.0 > 0) {
            self.error(
                &format!("{path}/three_d"),
                "what a chart draws cannot be turned and has no depth: its values could not be read off any more",
                Some("use only \"bevel\", \"contour\", \"material\" and \"light\" here"),
            );
        }
        Some(effects)
    }

    pub(crate) fn finish_chart(
        &mut self,
        e: &ChartEl,
        mut chart: Chart,
        frame: Rect,
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        if let Some(effects) = self.chart_effects(&e.finish, frame, path) {
            let all = chart.plots.iter_mut().flat_map(|p| &mut p.series);
            for s in all.filter(|s| !s.hidden && s.effects.is_none()) {
                s.effects = Some(effects.clone());
            }
        }
        if let Err(problem) = chart.check() {
            self.error(path, format!("the chart cannot be drawn: {problem}"), None);
            return;
        }
        // A chart is never decoration: without a description of its own it
        // says at least what it is.
        let own = self
            .described(e.alt.as_deref(), path)
            .filter(|a| !a.is_empty());
        let alt = own.unwrap_or_else(|| {
            let names: Vec<&str> = if chart.source.is_empty() {
                let all = chart.plots.iter().flat_map(|p| &p.series);
                all.map(|s| s.name.as_str()).take(8).collect()
            } else {
                // What the bars are made of says nothing.
                let all = chart.categories.iter();
                all.map(String::as_str).take(8).collect()
            };
            let what = format!("{} chart", e.kind.as_str());
            match &chart.title {
                Some(t) => format!("{what}: {t} ({})", names.join(", ")),
                None => format!("{what}: {}", names.join(", ")),
            }
        });
        let mut shape = Shape::new("Chart", frame, ShapeKind::Chart(Box::new(chart), ph));
        shape.path = path.to_owned();
        shape.alt = Some(alt.chars().take(crate::layout::MAX_ALT).collect());
        if let Some(n) = e
            .place
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
        out.push(shape);
    }

    // ----- composed elements -----

    /// The colour of cards on a layout: a second background, or a veil of
    /// the text colour where the background is coloured.
    pub(crate) fn card_fill(&self, ink: Color) -> Color {
        if ink == Color::scheme(SchemeColor::Tx1) {
            Color::scheme(SchemeColor::Bg2)
        } else {
            ink.with_alpha(0.12)
        }
    }

    fn card(
        &mut self,
        name: &str,
        frame: Rect,
        (fill, radius): (Color, f64),
        paras: Vec<Para>,
        insets: [f64; 4],
        path: &str,
    ) -> Shape {
        let anchor = VAlign::Top;
        let geometry = if radius > 0.0 {
            rounded(frame, radius)
        } else {
            Geometry::rect()
        };
        let mut text = Text {
            paras,
            insets,
            anchor,
            fit: self.fit,
            ..Text::empty()
        };
        // The words of all cards have been made smaller together.
        if text.fit == Fit::Shrink {
            text.fit = Fit::Report;
        }
        self.fit_within(&mut text, &geometry, frame, path);
        text.fit = self.fit;
        let mut shape = Shape::new(
            name,
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text,
                ph: None,
                inherit_frame: false,
                geometry,
                fill: Some(Fill::Solid(fill)),
                line: Some(Line::none()),
                effects: self.card_effects(),
            })),
        );
        shape.path = path.to_owned();
        shape
    }

    /// The width of the widest word of a text in a size of the design.
    fn widest_word(&mut self, text: &Inline, size: f64, path: &str) -> f64 {
        let size = self.pt(size);
        let mut widest = 0.0_f64;
        for word in text.to_plain().split([' ', '\n', '-']) {
            // Only measured: it does not count as a paragraph.
            let para = self.trial(|b| {
                b.line(
                    &Inline::plain(word),
                    size,
                    false,
                    Color::scheme(SchemeColor::Tx1),
                    Align::Left,
                    path,
                )
            });
            let probe = Text {
                paras: vec![para],
                insets: [0.0; 4],
                ..Text::empty()
            };
            widest = widest.max(natural_width(&probe, &self.fonts));
        }
        widest
    }

    /// The least and the usual height of key figures, and the height their
    /// words need without being made smaller.
    pub(crate) fn numbers_heights(
        &mut self,
        n: &crate::model::Numbers,
        width: f64,
    ) -> (f64, f64, f64) {
        let s = self.scale();
        let (min, usual) = if n.items.len() == 1 {
            (110.0 * s, 220.0 * s)
        } else {
            let rows = n
                .items
                .len()
                .div_ceil(self.figures_in_a_row(n.items.len(), width));
            let gaps = (rows as f64 - 1.0) * self.design.tokens.gap;
            (90.0 * s * rows as f64, 150.0 * s * rows as f64 + gaps)
        };
        let squeezed = self.squeezed;
        let ink = Color::scheme(SchemeColor::Tx1);
        let frame = Rect::new(0.0, 0.0, width, usual);
        let need = self.trial(|b| b.numbers(&n.items, n.cards, frame, ink, "", &mut Vec::new()));
        self.squeezed = squeezed;
        (min, usual, need)
    }

    /// Four figures stand in one row only where the row is wide enough.
    fn figures_in_a_row(&self, count: usize, width: f64) -> usize {
        match count {
            n if n > 4 => n.div_ceil(2),
            4 if width < 600.0 * self.plain_scale() => 2,
            n => n.max(1),
        }
    }

    /// Key figures. Tells the height their words need.
    pub(crate) fn numbers(
        &mut self,
        items: &[NumberItem],
        cards: bool,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) -> f64 {
        if items.is_empty() || items.len() > 6 {
            self.error(
                path,
                "there are 1 to 6 key figures",
                Some("show further figures on another slide or in a table"),
            );
            return 0.0;
        }
        for (i, item) in items.iter().enumerate() {
            let idle = [
                ("state", item.state != State::Neutral),
                ("trend", item.trend != Trending::None),
            ];
            for (key, _) in idle.iter().filter(|w| w.1 && item.detail.is_empty()) {
                self.warn(
                    &format!("{path}/{i}/{key}"),
                    format!(
                        "\"{key}\" is shown with the \"detail\" of a figure, and there is none"
                    ),
                    Some("add \"detail\", such as \"5 % more than last year\""),
                );
            }
        }
        let s = self.scale();
        let per_row = self.figures_in_a_row(items.len(), frame.w);
        let rows = items.len().div_ceil(per_row);
        let gap = self.design.tokens.gap;
        let dark = self.design.dark;
        // One or two figures carry the slide alone and are as large as that.
        let largest = match items.len() {
            1 => 88.0,
            2 => 56.0,
            _ => 40.0,
        };
        let cards = cards && items.len() > 1;
        let max_h = (150.0 + largest) * s * rows as f64 + gap * (rows as f64 - 1.0);
        let middle = |high: f64| {
            let high = high.min(frame.h);
            Rect::new(frame.x, frame.y + (frame.h - high) / 2.0, frame.w, high)
        };
        let mut area = middle(max_h);
        let fill = if cards {
            self.card_fill(ink)
        } else {
            ink.with_alpha(0.0)
        };
        let inset = if cards { 18.0 * s } else { 0.0 };
        let cell_w = area.columns(per_row, gap)[0].w;
        // Figures with an icon keep room for it on the left, all the same.
        let badge = (44.0 * s).min(cell_w * 0.28);
        let icons = items.iter().any(|i| i.icon.is_some());
        let words = items
            .iter()
            .filter(|_| icons)
            .map(|i| self.widest_word(&i.label, 14.0, path))
            .fold(0.0, f64::max);
        // In narrow cells the icon stands above the figure.
        let left = cell_w - 2.0 * inset - badge - 14.0 * s;
        let above = icons && left < words.max(96.0 * s);
        let badge = if above {
            (34.0 * s)
                .min(cell_w * 0.4)
                .min(area.rows(rows, gap)[0].h * 0.25)
        } else {
            badge
        };
        let beside = if icons && !above {
            badge + 14.0 * s
        } else {
            0.0
        };
        let on_top = if above { badge + 4.0 * s } else { 0.0 };

        // The figures are as large as the cards allow, and all of one size:
        // the longest figure decides.
        let avail = (cell_w - 2.0 * inset - beside).max(10.0);
        let family = self.fonts.family(&crate::text::FontRef::Heading).to_owned();
        let mut size = self.pt(largest);
        for item in items {
            let mut para = self.line(
                &Inline::plain(&unbroken(&item.value)),
                self.pt(largest),
                true,
                ink,
                Align::Left,
                path,
            );
            for r in &mut para.runs {
                r.style.font = crate::text::FontRef::Heading;
            }
            let probe = Text {
                paras: vec![para],
                insets: [0.0; 4],
                ..Text::empty()
            };
            // Widths of fonts without a table of their own are estimates.
            let slack = if crate::text::is_measured_exactly(&family, "") {
                1.06
            } else {
                1.15
            };
            let natural = natural_width(&probe, &self.fonts) * slack;
            if natural > avail {
                let fitting = (self.pt(largest) * avail / natural * 2.0).floor() / 2.0;
                size = size.min(fitting.max(self.pt(18.0)));
                // A figure that stays small while its words grow loses its
                // rank.
                if size < self.pt(largest * 0.6) {
                    self.squeezed += 1;
                }
            }
        }

        if words > avail + 0.5 {
            self.warn(
                path,
                "the labels have words that are wider than the figures' cells and will be broken",
                Some("use shorter labels, fewer figures, or give them more room"),
            );
        }

        // The words of every figure first: all figures stand at one height,
        // that of the cell with the most to say in the middle of its card.
        let mut texts: Vec<Text> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let p = format!("{path}/{i}");
            let color = item.color.map_or_else(|| self.accent_on_card(ink), |c| c.0);
            let value = Inline::plain(&unbroken(&item.value));
            let mut para = self.line(&value, size, true, color, Align::Left, &p);
            for r in &mut para.runs {
                r.style.font = crate::text::FontRef::Heading;
            }
            let mut paras = vec![para];
            if !item.label.is_empty() {
                let size = self.pt(14.0);
                let label = with_unit(&item.label);
                let mut label = self.line(&label, size, false, ink, Align::Left, &p);
                label.style.before = 2.0 * s;
                paras.push(label);
            }
            if !item.detail.is_empty() {
                let arrow = match item.trend {
                    Trending::Up => "▲ ",
                    Trending::Down => "▼ ",
                    Trending::Flat => "→ ",
                    Trending::None => "",
                };
                let mut spans = vec![Span::Text(arrow.to_owned())];
                spans.extend(with_unit(&item.detail).0);
                let size = self.pt(12.0);
                let mut detail = self.line(
                    &Inline(spans),
                    size,
                    false,
                    state_color(item.state, dark, true),
                    Align::Left,
                    &p,
                );
                detail.style.before = 6.0 * s;
                paras.push(detail);
            }
            texts.push(Text {
                paras,
                insets: [0.0; 4],
                ..Text::empty()
            });
        }
        let highest = |texts: &[Text], fonts: &crate::text::Fonts| {
            let high = texts.iter().map(|t| measure(t, avail, fonts).height);
            high.fold(0.0, f64::max)
        };
        let mut tallest = highest(&texts, &self.fonts);
        let around = 2.0 * inset + on_top;
        let gaps = gap * (rows as f64 - 1.0);
        // A little more than that: some programs squeeze the lines of text
        // that just fits.
        let need = (tallest + around + 4.0 * s) * rows as f64 + gaps;
        // Cards with much to say grow while there is room, but not to be set
        // larger on top of it.
        let usual = if items.len() == 1 { 220.0 } else { 150.0 };
        if self.zoom > 1.0 && need > usual * s * rows as f64 + gaps + 0.5 {
            self.squeezed += 1;
        }
        if need > area.h {
            area = middle(need);
            if self.fit == Fit::Grow {
                area.h = need;
            }
        }
        // Else the words of all are made smaller alike.
        let room = area.rows(rows, gap)[0].h - around;
        if tallest > room + 0.5 {
            self.squeezed += 1;
            let steps = [0.95, 0.9, 0.85, 0.8, 0.75, 0.7, 0.65, MIN_SCALE];
            let usual = texts.clone();
            for step in steps.iter().filter(|_| self.fit == Fit::Shrink) {
                texts.clone_from(&usual);
                texts.iter_mut().for_each(|t| t.scale(*step));
                tallest = highest(&texts, &self.fonts);
                if tallest <= room + 0.5 {
                    break;
                }
            }
        }
        let radius = if cards {
            self.design.tokens.radius
        } else {
            0.0
        };
        let mut texts = texts.into_iter();

        for (r, row) in area.rows(rows, gap).into_iter().enumerate() {
            let in_row = &items[r * per_row..((r + 1) * per_row).min(items.len())];
            for (i, (item, cell)) in in_row.iter().zip(row.columns(per_row, gap)).enumerate() {
                let p = format!("{path}/{}", r * per_row + i);
                let color = item.color.map_or_else(|| self.accent_on_card(ink), |c| c.0);
                let paras = texts.next().map(|t| t.paras).unwrap_or_default();
                let free = cell.h - 2.0 * inset - on_top - tallest;
                let insets = [
                    inset + beside,
                    inset + on_top + (free / 2.0).max(0.0),
                    inset,
                    inset,
                ];
                let look = (fill, radius);
                let mut shapes = vec![self.card("Key figure", cell, look, paras, insets, &p)];
                if let Some(icon) = item.icon {
                    let d = badge.min(cell.h * 0.8);
                    let y = if above {
                        // Right above the text.
                        cell.y + inset + (free / 2.0).max(0.0) - 4.0 * s
                    } else {
                        cell.y + (cell.h - d) / 2.0
                    };
                    let circle = Rect::new(cell.x + inset + (badge - d) / 2.0, y, d, d);
                    let faint = color.with_alpha(0.14);
                    shapes.extend(self.icon_badge(icon, circle, color, faint, None, &p));
                    let group = self.group();
                    for shape in &mut shapes {
                        shape.part_of = Some(group);
                    }
                }
                for shape in &mut shapes {
                    shape.item = Some((r * per_row + i) as u32);
                }
                out.append(&mut shapes);
            }
        }
        need
    }

    /// How tall a timeline has to be for its longest step.
    pub(crate) fn timeline_height(&mut self, items: &[TimelineItem], width: f64) -> f64 {
        let s = self.scale();
        // The line hangs at a share of the height, up to a fixed distance:
        // any height well beyond that gives the same.
        let frame = Rect::new(0.0, 0.0, width, 2000.0 * s);
        let mut shapes = Vec::new();
        let squeezed = self.squeezed;
        self.trial(|b| {
            b.timeline(
                items,
                frame,
                Color::scheme(SchemeColor::Tx1),
                "",
                &mut shapes,
            );
        });
        self.squeezed = squeezed;
        let need = shapes
            .iter()
            .filter(|f| f.name == "Step text")
            .filter_map(|f| {
                let t = f.text()?;
                Some(f.frame.y + measure(t, f.frame.w, &self.fonts).height)
            })
            .fold(0.0, f64::max);
        (need + 8.0 * s).max(110.0 * s)
    }

    pub(crate) fn timeline(
        &mut self,
        items: &[TimelineItem],
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        if items.is_empty() || items.len() > 8 {
            self.error(
                path,
                "a timeline has 1 to 8 steps",
                Some("group steps into phases, or use two slides"),
            );
            return;
        }
        let s = self.scale();
        let group = self.group();
        let n = items.len();
        let gap = 16.0 * s;
        let cols = frame.columns(n, gap);
        // Dots with an icon in them are larger, and then all of them are.
        let icons = items.iter().any(|i| i.icon.is_some());
        let dot = if icons {
            (38.0 * s).min(cols[0].w)
        } else {
            16.0 * s
        };
        let accent = self.accent_on(ink);
        // Long dates take several lines; the steps then begin lower.
        let mut dates = 0.0_f64;
        for (item, col) in items.iter().zip(&cols).filter(|(i, _)| !i.when.is_empty()) {
            let size = self.pt(13.0);
            let para = self.line(&item.when, size, true, accent, Align::Left, path);
            let text = Text {
                paras: vec![para],
                insets: [0.0; 4],
                ..Text::empty()
            };
            dates = dates.max(measure(&text, col.w, &self.fonts).height);
        }
        let line_y = if icons {
            (26.0 * s + dot / 2.0).min(frame.h * 0.4)
        } else {
            (40.0 * s).min(frame.h * 0.3)
        }
        .max((dates + 6.0 * s + dot / 2.0).min(frame.h * 0.5))
            + frame.y;
        let before = out.len();

        // The line, and over it the part that is done.
        let rule = Rect::new(frame.x, line_y - 1.0 * s, frame.w, 2.0 * s);
        out.push(Shape::block(
            "Timeline",
            rule,
            Geometry::rect(),
            ink.with_alpha(0.2),
        ));
        let reached = items
            .iter()
            .rposition(|i| matches!(i.state, State::Done | State::Active | State::Good));
        if let Some(last) = reached {
            let w = cols[last].x + dot / 2.0 - frame.x;
            out.push(Shape::block(
                "Progress",
                Rect::new(frame.x, line_y - 1.5 * s, w, 3.0 * s),
                Geometry::rect(),
                accent,
            ));
        }
        for (i, (item, col)) in items.iter().zip(&cols).enumerate() {
            let p = format!("{path}/{i}");
            let first_of_item = out.len();
            let ring = Rect::new(col.x, line_y - dot / 2.0, dot, dot);
            let (fill, line) = match item.state {
                State::Done | State::Good => (accent, Line::solid(accent, Emu::from_pt(2.0 * s))),
                State::Active => (
                    Color::scheme(SchemeColor::Bg1),
                    Line::solid(accent, Emu::from_pt(3.5 * s)),
                ),
                State::Warning | State::Bad => {
                    let c = state_color(item.state, false, false);
                    (c, Line::solid(c, Emu::from_pt(2.0 * s)))
                }
                State::Planned | State::Neutral => (
                    Color::scheme(SchemeColor::Bg1),
                    Line::solid(ink.with_alpha(0.45), Emu::from_pt(2.0 * s)),
                ),
            };
            let mut node =
                Shape::block("Step", ring, Geometry::Preset("ellipse", Vec::new()), fill);
            if let ShapeKind::Text(t) = &mut node.kind {
                t.line = Some(line);
            }
            out.push(node);
            if let Some(icon) = item.icon {
                let side = dot * 0.54;
                let at = Rect::new(
                    ring.x + (dot - side) / 2.0,
                    ring.y + (dot - side) / 2.0,
                    side,
                    side,
                );
                let color = match item.state {
                    State::Planned | State::Neutral => self.ink_on(&fill).with_alpha(0.6),
                    State::Active if accent != ink => accent,
                    _ => self.ink_on(&fill),
                };
                out.extend(self.icon(icon, at, color, None, &p));
            }
            if !item.when.is_empty() {
                let size = self.pt(13.0);
                let para = self.line(&item.when, size, true, accent, Align::Left, &p);
                let at = Rect::new(
                    col.x,
                    frame.y,
                    col.w,
                    (line_y - dot / 2.0 - 6.0 * s - frame.y).max(14.0),
                );
                let mut label = self.label("When", at, vec![para], VAlign::Bottom, &p);
                if let ShapeKind::Text(t) = &mut label.kind {
                    t.text.fit = self.fit;
                    self.fit_text(&mut t.text, at.w, at.h, &p);
                }
                out.push(label);
            }
            let mut paras = Vec::new();
            if !item.title.is_empty() {
                let size = self.pt(15.0);
                paras.push(self.line(&item.title, size, true, ink, Align::Left, &p));
            }
            if !item.text.is_empty() {
                let size = self.pt(12.5);
                let mut para = self.line(
                    &item.text,
                    size,
                    false,
                    ink.with_alpha(0.7),
                    Align::Left,
                    &p,
                );
                para.style.before = 4.0 * s;
                paras.push(para);
            }
            if !paras.is_empty() {
                let top = line_y + dot / 2.0 + 10.0 * s;
                let at = Rect::new(col.x, top, col.w, (frame.bottom() - top).max(20.0));
                let mut text = Text {
                    paras,
                    insets: [0.0; 4],
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, at.w, at.h, &p);
                let mut shape = Shape::new(
                    "Step text",
                    at,
                    ShapeKind::Text(Box::new(TextShape {
                        text,
                        ph: None,
                        inherit_frame: false,
                        geometry: Geometry::rect(),
                        fill: None,
                        line: None,
                        effects: None,
                    })),
                );
                shape.path = p;
                out.push(shape);
            }
            for shape in &mut out[first_of_item..] {
                shape.item = Some(i as u32);
            }
        }
        for shape in &mut out[before..] {
            shape.part_of = Some(group);
            if shape.path.is_empty() {
                shape.path = path.to_owned();
            }
        }
    }

    pub(crate) fn status(
        &mut self,
        e: &Status,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        if e.items.is_empty() || e.items.len() > 10 {
            self.error(path, "a status overview has 1 to 10 lines", None);
            return;
        }
        let s = self.scale();
        let group = self.group();
        let n = e.items.len();
        let row_h = (frame.h / n as f64).min(58.0 * s);
        let badge_w = 104.0 * s;
        let gap = 18.0 * s;
        // Topics with an icon keep room for it on the left, all the same.
        let icon_side = 20.0 * s;
        let icon_room = if e.items.iter().any(|i| i.icon.is_some()) {
            icon_side + 10.0 * s
        } else {
            0.0
        };
        let label_w = ((frame.w - badge_w - 2.0 * gap) * 0.28).max(60.0) + icon_room;
        let before = out.len();
        let lang = self.lang.clone();
        for (i, item) in e.items.iter().enumerate() {
            let p = format!("{path}/items/{i}");
            let first_of_item = out.len();
            let row = Rect::new(frame.x, frame.y + row_h * i as f64, frame.w, row_h);
            if i > 0 {
                out.push(Shape::block(
                    "Rule",
                    Rect::new(row.x, row.y - 0.4, row.w, 0.8),
                    Geometry::rect(),
                    ink.with_alpha(0.15),
                ));
            }
            // The badge.
            let pill_h = (24.0 * s).min(row_h * 0.7);
            let pill = Rect::new(row.x, row.y + (row_h - pill_h) / 2.0, badge_w, pill_h);
            let word = item
                .badge
                .clone()
                .filter(|b| !b.trim().is_empty())
                .unwrap_or_else(|| state_word(item.state, lang.as_deref()).to_owned());
            let size = self.pt(10.5);
            let mut para = self.line(
                &Inline::plain(&word),
                size,
                true,
                Color::rgb(255, 255, 255),
                Align::Center,
                &p,
            );
            for r in &mut para.runs {
                r.style.upper = true;
                r.style.tracking = 0.4;
            }
            let mut text = Text {
                paras: vec![para],
                insets: [4.0 * s, 0.0, 4.0 * s, 0.0],
                anchor: VAlign::Middle,
                fit: self.fit,
                ..Text::empty()
            };
            let geometry = Geometry::Preset("roundRect", vec![("adj", 50_000)]);
            self.fit_within(&mut text, &geometry, pill, &p);
            let mut badge = Shape::new(
                "Status",
                pill,
                ShapeKind::Text(Box::new(TextShape {
                    text,
                    ph: None,
                    inherit_frame: false,
                    geometry,
                    fill: Some(Fill::Solid(state_color(item.state, false, false))),
                    line: Some(Line::none()),
                    effects: None,
                })),
            );
            badge.path.clone_from(&p);
            out.push(badge);
            // Topic and explanation.
            let mut x = row.x + badge_w + gap;
            let (topic_x, label_w) = (x + icon_room, (label_w - icon_room).max(20.0));
            if let Some(icon) = item.icon {
                let side = icon_side.min(row_h * 0.7);
                let at = Rect::new(x, row.y + (row_h - side) / 2.0, side, side);
                let color = self.accent_on(ink);
                out.extend(self.icon(icon, at, color, None, &p));
            }
            if !item.label.is_empty() {
                let size = self.pt(15.0);
                let para = self.line(&item.label, size, true, ink, Align::Left, &p);
                let at = Rect::new(topic_x, row.y, label_w, row_h);
                let mut text = Text {
                    paras: vec![para],
                    insets: [0.0; 4],
                    anchor: VAlign::Middle,
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, at.w, at.h, &p);
                let mut shape = self.label("Topic", at, Vec::new(), VAlign::Middle, &p);
                if let ShapeKind::Text(t) = &mut shape.kind {
                    t.text = text;
                }
                out.push(shape);
            }
            x += icon_room + label_w + gap;
            if !item.text.is_empty() {
                let size = self.pt(13.5);
                let para = self.line(
                    &item.text,
                    size,
                    false,
                    ink.with_alpha(0.8),
                    Align::Left,
                    &p,
                );
                let at = Rect::new(x, row.y, (row.right() - x).max(20.0), row_h);
                let mut text = Text {
                    paras: vec![para],
                    insets: [0.0, 3.0 * s, 0.0, 3.0 * s],
                    anchor: VAlign::Middle,
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, at.w, at.h, &p);
                let mut shape = self.label("Explanation", at, Vec::new(), VAlign::Middle, &p);
                if let ShapeKind::Text(t) = &mut shape.kind {
                    t.text = text;
                }
                out.push(shape);
            }
            for shape in &mut out[first_of_item..] {
                shape.item = Some(i as u32);
            }
        }
        for shape in &mut out[before..] {
            shape.part_of = Some(group);
        }
    }

    fn grid(count: usize, wanted: Option<u8>, wide: bool) -> usize {
        match wanted {
            Some(c) => usize::from(c.clamp(1, 6)).min(count.max(1)),
            None => match count {
                0..=3 => count.max(1),
                4 => {
                    if wide {
                        4
                    } else {
                        2
                    }
                }
                5 | 6 | 9 => 3,
                _ => 4,
            },
        }
    }

    /// A see-through colour as it looks on the background of the slides.
    pub(crate) fn over_background(&self, color: Color) -> Color {
        let back = self.design.rgb(&Color::scheme(SchemeColor::Bg1));
        let [r, g, b] = self.design.rgb_over(&color, back);
        Color::rgb(r, g, b)
    }

    pub(crate) fn cards(
        &mut self,
        e: &Cards,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        if e.items.is_empty() || e.items.len() > 12 {
            self.error(path, "there are 1 to 12 cards", None);
            return;
        }
        let s = self.scale();
        let gap = self.design.tokens.gap * 0.75;
        let cols = Self::grid(
            e.items.len(),
            e.columns,
            frame.w > 600.0 * self.plain_scale(),
        );
        let rows = e.items.len().div_ceil(cols);

        // Lay the cards out once to learn how tall the tallest one has to
        // be. Cards are no taller than that: a little text in a tall box
        // looks lost.
        let icons = e.items.iter().any(|i| i.icon.is_some());
        let cell = frame.columns(cols, gap)[0];
        let height = (frame.h - gap * (rows as f64 - 1.0)) / rows as f64;
        // Cards that each fill a row have their icon beside the text, and so
        // have cards whose text would not fit below it.
        let mut badge = Badge {
            beside: cols == 1 && frame.w > 320.0 * s,
            side: 42.0 * s,
        };
        if icons && !badge.beside && !e.items.iter().any(|i| i.picture.is_some()) {
            let tall = Rect::new(frame.x, frame.y, frame.w, 20.0 * frame.h);
            if self.card_height(e, tall, ink, path, badge) > height {
                badge = Badge {
                    beside: cell.w > 190.0 * s,
                    side: 30.0 * s,
                };
            }
        }
        let need = self.card_height(e, frame, ink, path, badge);
        let wanted = (need + 6.0 * s).max(96.0 * s) * rows as f64 + gap * (rows as f64 - 1.0);
        let frame = if wanted < frame.h {
            Rect::new(frame.x, frame.y + (frame.h - wanted) / 2.0, frame.w, wanted)
        } else {
            frame
        };
        self.cards_in(e, frame, ink, path, badge, out);
    }

    /// How tall the tallest card has to be.
    fn card_height(&mut self, e: &Cards, frame: Rect, ink: Color, path: &str, badge: Badge) -> f64 {
        let mut trial = Vec::new();
        self.trial(|b| b.cards_in(e, frame, ink, path, badge, &mut trial));
        let (mut need, mut top) = (0.0_f64, frame.y);
        for shape in &trial {
            match shape.text() {
                Some(t) if shape.name == "Card text" => {
                    let w = (shape.frame.w - t.insets[0] - t.insets[2]).max(1.0);
                    let h = measure(t, w, &self.fonts).height + t.insets[1] + t.insets[3];
                    need = need.max(shape.frame.y - top + h);
                }
                _ if shape.name == "Card" => top = shape.frame.y,
                _ => {}
            }
        }
        need
    }

    fn cards_in(
        &mut self,
        e: &Cards,
        frame: Rect,
        ink: Color,
        path: &str,
        badge: Badge,
        out: &mut Vec<Shape>,
    ) {
        let s = self.scale();
        let gap = self.design.tokens.gap * 0.75;
        let cols = Self::grid(
            e.items.len(),
            e.columns,
            frame.w > 600.0 * self.plain_scale(),
        );
        let rows = e.items.len().div_ceil(cols);
        let fill = self.card_fill(ink);
        let beside = badge.beside && e.items.iter().any(|i| i.icon.is_some());
        for (r, row) in frame.rows(rows, gap).into_iter().enumerate() {
            // Cards of one row begin their text at one height.
            let in_row = &e.items[r * cols..((r + 1) * cols).min(e.items.len())];
            let room = in_row.iter().any(|i| i.icon.is_some());
            for (ci, cell) in row.columns(cols, gap).into_iter().enumerate() {
                let Some(item) = e.items.get(r * cols + ci) else {
                    break;
                };
                let p = format!("{path}/items/{}", r * cols + ci);
                let group = self.group();
                let before = out.len();
                let pad = 16.0 * s;
                let mut text_area = cell;
                let accent = item.color.map_or_else(|| self.accent_on(ink), |c| c.0);
                out.push(Shape::block(
                    "Card",
                    cell,
                    rounded(cell, self.design.tokens.radius),
                    fill,
                ));
                if let Some(pic) = &item.picture {
                    let h = (cell.h * 0.42).min(cell.w * 0.75);
                    let at = Rect::new(cell.x + pad * 0.5, cell.y + pad * 0.5, cell.w - pad, h);
                    let mut pic = pic.clone();
                    if pic.fit == PictureFit::Contain {
                        pic.fit = PictureFit::Cover;
                    }
                    if pic.mask == Mask::None {
                        pic.mask = Mask::Rounded;
                    }
                    self.picture(&pic, at, &format!("{p}/picture"), None, out);
                    text_area = Rect::new(
                        cell.x,
                        at.bottom(),
                        cell.w,
                        (cell.bottom() - at.bottom()).max(20.0),
                    );
                }
                let mut insets = [pad; 4];
                let d = badge.side.min(cell.w * 0.4).min(cell.h * 0.4);
                if beside {
                    insets[0] = pad * 2.0 + d;
                }
                if room {
                    let y = if beside {
                        text_area.y + (text_area.h - d) / 2.0
                    } else {
                        text_area.y + pad
                    };
                    let at = Rect::new(text_area.x + pad, y, d, d);
                    let faint = accent.with_alpha(0.14);
                    if let Some(icon) = item.icon {
                        out.extend(self.icon_badge(icon, at, accent, faint, None, &p));
                    }
                    if !beside {
                        let top = at.bottom() - pad * 0.3;
                        let rest = (cell.bottom() - top).max(20.0);
                        text_area = Rect::new(cell.x, top, cell.w, rest);
                    }
                }
                let mut paras = Vec::new();
                if !item.kicker.is_empty() {
                    let size = self.pt(11.0);
                    let mut k = self.line(&item.kicker, size, true, accent, Align::Left, &p);
                    for r in &mut k.runs {
                        r.style.upper = true;
                        r.style.tracking = 0.6;
                    }
                    paras.push(k);
                }
                if !item.title.is_empty() {
                    let size = self.pt(16.0);
                    let mut t = self.line(&item.title, size, true, ink, Align::Left, &p);
                    t.style.before = if paras.is_empty() { 0.0 } else { 3.0 * s };
                    paras.push(t);
                }
                if !item.text.is_empty() {
                    let blocks: Vec<(&Block, usize)> = item.text.0.iter().zip(0..).collect();
                    let size = self.pt(13.0);
                    let body = self.free_text(
                        &blocks,
                        size,
                        ink.with_alpha(0.75),
                        &TextStyle::default(),
                        &format!("{p}/text"),
                    );
                    for (i, mut para) in body.paras.into_iter().enumerate() {
                        if i == 0 && !paras.is_empty() {
                            para.style.before = 6.0 * s;
                        }
                        paras.push(para);
                    }
                }
                let mut text = Text {
                    paras,
                    insets,
                    anchor: if beside { VAlign::Middle } else { VAlign::Top },
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, text_area.w, text_area.h, &p);
                let mut shape = self.label("Card text", text_area, Vec::new(), VAlign::Top, &p);
                if let ShapeKind::Text(t) = &mut shape.kind {
                    t.text = text;
                }
                out.push(shape);
                for shape in &mut out[before..] {
                    shape.part_of = Some(group);
                    if shape.path.is_empty() {
                        shape.path.clone_from(&p);
                    }
                }
            }
        }
    }

    pub(crate) fn team(
        &mut self,
        items: &[Member],
        columns: Option<u8>,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        if items.is_empty() || items.len() > 12 {
            self.error(path, "a team has 1 to 12 people", None);
            return;
        }
        let s = self.scale();
        let gap = self.design.tokens.gap;
        let cols = match columns {
            Some(_) => Self::grid(items.len(), columns, true),
            None => match items.len() {
                n @ 1..=5 => n,
                6 | 9 => 3,
                _ => 4,
            },
        };
        let rows = items.len().div_ceil(cols);
        let accent = Color::scheme(SchemeColor::Accent(1));
        let max_h = 250.0 * s * rows as f64 + gap * (rows as f64 - 1.0);
        let area = if frame.h > max_h {
            Rect::new(frame.x, frame.y + (frame.h - max_h) / 2.0, frame.w, max_h)
        } else {
            frame
        };
        for (r, row) in area.rows(rows, gap).into_iter().enumerate() {
            for (ci, cell) in row.columns(cols, gap).into_iter().enumerate() {
                let Some(item) = items.get(r * cols + ci) else {
                    break;
                };
                let p = format!("{path}/{}", r * cols + ci);
                let group = self.group();
                let before = out.len();
                let d = (cell.w * 0.6).min(cell.h * 0.48).min(120.0 * s);
                let face = Rect::new(cell.x + (cell.w - d) / 2.0, cell.y, d, d);
                match (&item.picture, item.icon) {
                    (None, Some(icon)) => {
                        let faint = accent.with_alpha(0.14);
                        out.extend(self.icon_badge(icon, face, accent, faint, None, &p));
                    }
                    (Some(pic), _) => {
                        let mut pic = pic.clone();
                        pic.mask = Mask::Circle;
                        if pic.alt.is_none() {
                            // The name stands next to the portrait.
                            pic.alt = Some(String::new());
                        }
                        self.picture(&pic, face, &format!("{p}/picture"), None, out);
                    }
                    (None, None) => {
                        // Initials in a circle stand in for a portrait.
                        let name = item.name.to_plain();
                        let initials: String = name
                            .split_whitespace()
                            .filter_map(|w| w.chars().next())
                            .filter(|ch| ch.is_alphabetic())
                            .take(2)
                            .flat_map(char::to_uppercase)
                            .collect();
                        let size = (d * 0.36 * 2.0).round() / 2.0;
                        let para = self.line(
                            &Inline::plain(&initials),
                            size.max(8.0),
                            true,
                            accent,
                            Align::Center,
                            &p,
                        );
                        let mut circle = Shape::new(
                            "Initials",
                            face,
                            ShapeKind::Text(Box::new(TextShape {
                                text: Text {
                                    paras: vec![para],
                                    insets: [0.0; 4],
                                    anchor: VAlign::Middle,
                                    fit: crate::model::Fit::Report,
                                    ..Text::empty()
                                },
                                ph: None,
                                inherit_frame: false,
                                geometry: Geometry::Preset("ellipse", Vec::new()),
                                fill: Some(Fill::Solid(accent.with_alpha(0.14))),
                                line: Some(Line::none()),
                                effects: None,
                            })),
                        );
                        circle.decorative = true;
                        circle.alt = Some(String::new());
                        out.push(circle);
                    }
                }
                let mut paras = Vec::new();
                if !item.name.is_empty() {
                    let size = self.pt(15.0);
                    paras.push(self.line(&item.name, size, true, ink, Align::Center, &p));
                }
                if !item.role.is_empty() {
                    let size = self.pt(12.5);
                    let mut para = self.line(&item.role, size, false, accent, Align::Center, &p);
                    para.style.before = 2.0 * s;
                    paras.push(para);
                }
                if !item.text.is_empty() {
                    let size = self.pt(11.5);
                    let mut para = self.line(
                        &item.text,
                        size,
                        false,
                        ink.with_alpha(0.7),
                        Align::Center,
                        &p,
                    );
                    para.style.before = 5.0 * s;
                    paras.push(para);
                }
                let top = face.bottom() + 10.0 * s;
                let at = Rect::new(cell.x, top, cell.w, (cell.bottom() - top).max(20.0));
                let mut text = Text {
                    paras,
                    insets: [0.0; 4],
                    fit: self.fit,
                    ..Text::empty()
                };
                self.fit_text(&mut text, at.w, at.h, &p);
                let mut shape = self.label("Person", at, Vec::new(), VAlign::Top, &p);
                if let ShapeKind::Text(t) = &mut shape.kind {
                    t.text = text;
                }
                out.push(shape);
                for shape in &mut out[before..] {
                    shape.part_of = Some(group);
                    if shape.path.is_empty() {
                        shape.path.clone_from(&p);
                    }
                }
            }
        }
    }

    pub(crate) fn quote(
        &mut self,
        e: &Quote,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let s = self.scale();
        let group = self.group();
        let bar = Rect::new(frame.x, frame.y, 4.0 * s, frame.h);
        let mut rule = Shape::block(
            "Quote bar",
            bar,
            Geometry::rect(),
            Color::scheme(SchemeColor::Accent(1)),
        );
        rule.part_of = Some(group);
        rule.path = path.to_owned();
        out.push(rule);
        let mut paras = Vec::new();
        let size = self.pt(22.0);
        let mut quote = self.line(&e.text, size, false, ink, Align::Left, path);
        for r in &mut quote.runs {
            r.style.font = crate::text::FontRef::Heading;
        }
        paras.push(quote);
        if !e.by.is_empty() {
            let size = self.pt(14.0);
            let mut by = self.line(&e.by, size, true, ink, Align::Left, path);
            by.style.before = 12.0 * s;
            paras.push(by);
        }
        if !e.role.is_empty() {
            let size = self.pt(13.0);
            paras.push(self.line(
                &e.role,
                size,
                false,
                ink.with_alpha(0.65),
                Align::Left,
                path,
            ));
        }
        let at = Rect::new(
            frame.x + 22.0 * s,
            frame.y,
            (frame.w - 22.0 * s).max(20.0),
            frame.h,
        );
        let mut text = Text {
            paras,
            insets: [0.0; 4],
            anchor: VAlign::Middle,
            fit: self.fit,
            ..Text::empty()
        };
        self.fit_text(&mut text, at.w, at.h, path);
        let mut shape = self.label("Quote", at, Vec::new(), VAlign::Middle, path);
        if let ShapeKind::Text(t) = &mut shape.kind {
            t.text = text;
        }
        shape.part_of = Some(group);
        out.push(shape);
    }
}

fn blank_cell() -> TableCell {
    TableCell {
        text: Text {
            insets: [0.0; 4],
            ..Text::empty()
        },
        colspan: 1,
        rowspan: 1,
        merged_across: false,
        merged_down: false,
        fill: Some(Fill::None),
        borders: [None, None, None, None],
    }
}

/// A figure with its unit, kept on one line: "1.84 M€" does not break.
fn unbroken(value: &str) -> String {
    value.trim().replace(' ', "\u{00A0}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_stay_with_their_numbers() {
        for (text, want) in [
            ("spent of 2.40 M€", "spent of 2.40\u{a0}M€"),
            ("target below 9 % now", "target below 9\u{a0}% now"),
            ("5 $10 notes", "5 $10 notes"),
            ("a % b", "a % b"),
        ] {
            assert_eq!(with_unit(&Inline::plain(text)), Inline::plain(want));
        }
    }

    #[test]
    fn number_formats_are_checked() {
        for ok in [
            "0",
            "#,##0.00",
            "0%",
            "0.0\" M€\"",
            "[$€-407] #,##0",
            "0.0E+00",
        ] {
            assert!(is_number_format(ok), "{ok}");
        }
        for bad in ["", "<script>", "0\n0", &"0".repeat(65)] {
            assert!(!is_number_format(bad), "{bad:?}");
        }
    }
}
