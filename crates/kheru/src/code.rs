//! Program code on a slide: a box with text in a font of one width, in the
//! colours of its language, with numbers and marks on its lines.

use serde_json::{Value, json};

use kheru_ooxml::color::{Color, Rgb, SchemeColor, contrast, luminance};
use kheru_ooxml::drawing::{Fill, Geometry, Line};

use crate::decode::{Cx, Decode, Defs, object, suggest};
use crate::highlight::{self, Class};
use crate::layout::{Builder, fill_of, line_of, rounded};
use crate::model::{Align, Fit, Place, TextStyle};
use crate::scene::{Rect, Shape, ShapeKind, TextShape};
use crate::text::{
    FontRef, Marker, Para, Run, RunKind, Text, line_height, measure, paragraph_height,
};
use crate::values::{FillSpec, Finish, Length, Paint, StrokeSpec};

/// The size code has at most, unless the author sets one.
const LARGEST: f64 = 16.0;
/// The size code is made smaller to, before its lines are broken.
const BREAKING: f64 = 12.0;
/// The size it is made smaller to, broken or not, to fit a height.
const SMALLEST: f64 = 10.0;
/// The height of a line in font sizes: code needs a little air.
const LINE: f64 = 1.32;

object! {
    /// Program code or other text in which every space and line counts. It
    /// stands as a block of its own, or in a line of text if it is among
    /// other text.
    pub struct CodeEl {
        /// The code.
        pub text: String,
        /// The language, for colours: "rust", "python", "json", "sql",
        /// "html" and others. Without it all has one colour.
        pub language: Option<String>,
        /// Whether lines are numbered.
        pub line_numbers: bool,
        /// The number of the first line.
        pub first_line: u32 = 1,
        /// Numbers of lines to mark with a background.
        pub marked_lines: Vec<u32>,
        /// The background of marked lines, a light yellow by default.
        pub marked_fill: Option<Paint>,
        /// Up to which column a tab reaches: a multiple of this number.
        pub tab: u32 = 2,
        /// The background. A quiet one by default; "none" for none.
        pub fill: Option<FillSpec>,
        /// The border. None by default.
        pub stroke: Option<StrokeSpec>,
        /// How round the corners are.
        pub radius: Option<Length>,
        /// The space between the edge and the code.
        pub inset: Option<Length>,
    }
    flatten(place: Place, finish: Finish, style: TextStyle)
    required(text)
}

/// Code as the body of a slide: its text, or the whole element.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeShort(
    pub CodeEl,
    /// Whether it was given as a text alone.
    pub bool,
);

impl Decode for CodeShort {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => Some(Self(
                CodeEl {
                    text: s.clone(),
                    ..CodeEl::default()
                },
                true,
            )),
            other => CodeEl::decode(other, cx).map(|e| Self(e, false)),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, CodeEl::schema(defs)] })
    }
}

/// A colour moved towards black or white until it can be read on all of
/// these backgrounds, or as near to that as it gets.
fn readable(color: Rgb, backs: &[Rgb]) -> Rgb {
    let worst = |c: Rgb| {
        backs
            .iter()
            .map(|b| contrast(c, *b))
            .fold(f64::INFINITY, f64::min)
    };
    let towards = |end: u8, share: f64| {
        color.map(|v| (f64::from(v) + (f64::from(end) - f64::from(v)) * share).round() as u8)
    };
    let mut best = color;
    for step in 0..=10 {
        for end in [0, 255] {
            let c = towards(end, f64::from(step) / 10.0);
            if worst(c) >= 4.5 {
                return c;
            }
            if worst(c) > worst(best) {
                best = c;
            }
        }
    }
    best
}

impl Builder<'_> {
    fn code_leading(e: &CodeEl) -> f64 {
        e.style.leading.map_or(1.0, |l| l.0.clamp(0.5, 3.0))
    }

    /// The text of a piece of code in one size.
    fn code_text(&self, e: &CodeEl, lines: &[highlight::Line], ink: Color, size: f64) -> Text {
        let mut level = self.design.other.clone();
        level.chars.lang = None;
        let mut chars = level.chars.clone();
        chars.font = FontRef::Named(self.design.code_font.clone());
        chars.color = ink;
        // What decides how much room the text takes. All that the author
        // set, with what is wrong about it, comes when it is drawn.
        if let Some(f) = e.style.font.as_deref().map(str::trim)
            && !f.is_empty()
        {
            chars.font = FontRef::from_name(f);
        }
        if let Some(w) = e.style.weight {
            chars.bold = w.is_bold();
        }
        if let Some(t) = e.style.tracking {
            chars.tracking = t.0.clamp(-20.0, 100.0);
        }
        if let Some(c) = e.style.case {
            chars.upper = c == crate::model::Case::Upper;
        }
        let digits = (u64::from(e.first_line) + lines.len() as u64).to_string();
        let hang = if e.line_numbers {
            (digits.len() as f64 + 1.5) * 0.6 * size
        } else {
            0.0
        };
        let mut para = level.para.clone();
        para.align = Align::Left;
        para.leading = LINE * size / line_height(size) * Self::code_leading(e);
        para.exact = true;
        para.before = 0.0;
        para.after = 0.0;
        para.margin = hang;
        para.indent = -hang;
        para.marker = if e.line_numbers {
            Marker::Number("arabicPlain", e.first_line)
        } else {
            Marker::None
        };
        para.marker_color = e.line_numbers.then(|| ink.with_alpha(0.6));
        chars.size = size;
        let paras = lines
            .iter()
            .map(|line| {
                let mut runs: Vec<Run> = line
                    .iter()
                    .map(|(text, _)| Run {
                        kind: RunKind::Text,
                        text: text.clone(),
                        style: chars.clone(),
                        link: None,
                    })
                    .collect();
                if runs.is_empty() {
                    // PowerPoint counts only lines that hold something.
                    runs.push(Run {
                        kind: RunKind::Text,
                        text: " ".to_owned(),
                        style: chars.clone(),
                        link: None,
                    });
                }
                Para {
                    level: 0,
                    depth: 0,
                    style: para.clone(),
                    runs,
                    base: level.clone(),
                }
            })
            .collect();
        Text {
            paras,
            fit: Fit::Report,
            ..Text::empty()
        }
    }

    fn code_inset(&self, e: &CodeEl) -> f64 {
        let bare = matches!(e.fill, Some(FillSpec::None)) && e.stroke.is_none();
        e.inset
            .map_or(if bare { 0.0 } else { 14.0 * self.scale() }, |l| {
                l.0.clamp(0.0, 200.0)
            })
    }

    /// The lines of the code in their pieces, and the size in which they
    /// fit a width, and a height if there is one.
    fn code_size(&self, e: &CodeEl, lines: &[highlight::Line], room: (f64, Option<f64>)) -> f64 {
        if let Some(s) = e.style.size {
            return s.0.clamp(1.0, 400.0);
        }
        let inset = self.code_inset(e);
        // The letters grow with the size, the space between them does not.
        let width_at = |size: f64| {
            let probe = self.code_text(e, lines, Color::scheme(SchemeColor::Tx1), size);
            crate::text::natural_width(&probe, &self.fonts)
        };
        let (small, large) = (width_at(100.0), width_at(200.0));
        let wide = (large - small).max(1.0) / 100.0;
        let fixed = small - wide * 100.0;
        let tall = lines.len().max(1) as f64 * LINE * Self::code_leading(e);
        let most = LARGEST * self.scale();
        let by_width = (room.0 - inset * 2.0 - fixed) / wide;
        let by_height = room.1.map_or(most, |h| (h - inset * 2.0) / tall);
        let (breaking, least) = (BREAKING * self.scale(), SMALLEST * self.scale());
        let size = by_width.max(breaking).min(by_height).min(most);
        let mut size = ((size * 2.0 + 1e-6).floor() / 2.0).max(least);
        // Broken lines take more height than was reckoned.
        if let Some(high) = room.1.filter(|_| by_width < size) {
            let inner = (room.0 - inset * 2.0).max(1.0);
            while size > least {
                let text = self.code_text(e, lines, Color::scheme(SchemeColor::Tx1), size);
                if measure(&text, inner, &self.fonts).height + inset * 2.0 <= high + 0.5 {
                    break;
                }
                size = (size - 0.5).max(least);
            }
        }
        size
    }

    fn code_lines(&self, e: &CodeEl) -> Vec<highlight::Line> {
        // A line end at the end is not a line of its own.
        let text = highlight::even_out(&e.text, e.tab.clamp(1, 16) as usize);
        highlight::lines(
            text.strip_suffix('\n').unwrap_or(&text),
            e.language.as_deref(),
        )
    }

    /// The height code takes in a column: as it would like, and at least.
    pub(crate) fn code_height(&mut self, e: &CodeEl, width: f64) -> (f64, f64) {
        if e.text.len() > self.limits.max_text_bytes {
            return (60.0, 60.0);
        }
        // More than may be drawn is not measured either; drawing it says so.
        self.code_bytes = self.code_bytes.saturating_add(e.text.len());
        if self.spent() || self.code_bytes / 8 > self.limits.max_text_bytes.max(1 << 20) {
            return (60.0, 60.0);
        }
        let lines = self.code_lines(e);
        let inset = self.code_inset(e) * 2.0;
        let size = self.code_size(e, &lines, (width, None));
        let high = |size: f64| {
            let text = self.code_text(e, &lines, Color::scheme(SchemeColor::Tx1), size);
            measure(&text, (width - inset).max(1.0), &self.fonts).height + inset
        };
        let least = if e.style.size.is_some() {
            size
        } else {
            size.min(SMALLEST * self.scale())
        };
        (high(size), high(least))
    }

    /// Code in its box.
    pub(crate) fn code(
        &mut self,
        e: &CodeEl,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        if e.text.len() > self.limits.max_text_bytes {
            let most = self.limits.max_text_bytes;
            self.error(
                &format!("{path}/text"),
                format!("the code is longer than {most} bytes"),
                Some("show the part that matters"),
            );
            return;
        }
        if !(1..=32_767).contains(&e.first_line) {
            self.error(
                &format!("{path}/first_line"),
                "the first line is numbered 1 to 32767",
                None,
            );
            return;
        }
        if !(1..=16).contains(&e.tab) {
            self.error(
                &format!("{path}/tab"),
                "a tab reaches 1 to 16 columns",
                None,
            );
            return;
        }
        for (key, idle, other) in [
            (
                "first_line",
                e.first_line != 1 && !e.line_numbers,
                "line_numbers",
            ),
            (
                "marked_fill",
                e.marked_fill.is_some() && e.marked_lines.is_empty(),
                "marked_lines",
            ),
        ] {
            // Lines are marked by their numbers, also where none are shown.
            if idle && (key != "first_line" || e.marked_lines.is_empty()) {
                self.warn(
                    &format!("{path}/{key}"),
                    format!("\"{key}\" does nothing without \"{other}\""),
                    None,
                );
            }
        }
        if let Some(name) = e.language.as_deref().filter(|l| !highlight::knows(l)) {
            let shown: String = name.chars().take(40).collect();
            let hint = suggest(name, &highlight::names());
            self.warn(
                &format!("{path}/language"),
                format!("\"{shown}\" is not a language with colours; the code has one colour"),
                hint.as_deref(),
            );
        }
        let lines = self.code_lines(e);
        if e.text.trim().is_empty() {
            self.warn(&format!("{path}/text"), "there is no code", None);
            return;
        }
        let pieces = lines.iter().map(|l| l.len().max(1)).sum();
        if !self.count_added(lines.len(), pieces, path) {
            return;
        }
        let inset = self.code_inset(e);
        let size = self.code_size(e, &lines, (frame.w, Some(frame.h)));
        let mut text = self.code_text(e, &lines, ink, size);

        // The box is as high as its code, unless its height is given.
        let inner = (frame.w - inset * 2.0).max(1.0);
        let need = measure(&text, inner, &self.fonts).height + inset * 2.0;
        let mut frame = frame;
        if e.place.height.is_none() && e.place.area.is_none() {
            frame.h = frame.h.min(need);
        }
        if need > frame.h + 0.5 {
            self.warn(
                path,
                format!(
                    "the code needs {need:.0} points of height but has {:.0}",
                    frame.h
                ),
                Some("show fewer lines, or split the code over several slides"),
            );
        }

        // What the code is written on, to choose colours that can be read.
        let bare = self.design.rgb(&if ink == Color::scheme(SchemeColor::Tx1) {
            Color::scheme(SchemeColor::Bg1)
        } else {
            self.design.panel
        });
        let fill = e
            .fill
            .as_ref()
            .map_or_else(|| Fill::Solid(self.card_fill(ink)), fill_of);
        let back = match &fill {
            Fill::Solid(c) => self.design.rgb_over(c, bare),
            Fill::Gradient(g) => g
                .stops
                .first()
                .map_or(bare, |s| self.design.rgb_over(&s.1, bare)),
            _ => bare,
        };
        let dark = luminance(back) < 0.3;
        let marked_fill = e.marked_fill.map_or(
            if dark {
                Color::rgb(0xFB, 0xBF, 0x24).with_alpha(0.22)
            } else {
                Color::rgb(0xFF, 0xF0, 0xB3)
            },
            |p| p.0,
        );
        let marked_back = self.design.rgb_over(&marked_fill, back);
        let mut marked = vec![false; lines.len()];
        for (i, n) in e.marked_lines.iter().enumerate() {
            let at = n.checked_sub(e.first_line).map(|k| k as usize);
            match at.filter(|k| *k < lines.len()) {
                Some(k) => marked[k] = true,
                None => self.warn(
                    &format!("{path}/marked_lines/{i}"),
                    format!("there is no line {n}"),
                    Some(&format!(
                        "the lines are {} to {}",
                        e.first_line,
                        u64::from(e.first_line) + lines.len() as u64 - 1
                    )),
                ),
            }
        }

        // The colours: those of the language on top of what the author set.
        let plain = {
            let mut base = text.paras[0].runs[0].style.clone();
            self.apply(
                &mut base,
                &TextStyle {
                    size: None,
                    ..e.style.clone()
                },
                path,
            );
            if e.style.color.is_none() {
                let rgb = self.design.rgb_over(&base.color, back);
                if contrast(rgb, back) < 4.5 {
                    let [r, g, b] = readable(rgb, &[back]);
                    base.color = Color::rgb(r, g, b);
                }
            }
            base
        };
        let colored = |class: Class, backs: &[Rgb]| {
            class.color(dark).map(|c| {
                let [r, g, b] = readable(c, backs);
                Color::rgb(r, g, b)
            })
        };
        for ((para, line), marked) in text.paras.iter_mut().zip(&lines).zip(&marked) {
            let on = if *marked { marked_back } else { back };
            for (i, run) in para.runs.iter_mut().enumerate() {
                let class = line.get(i).map_or(Class::Plain, |p| p.1);
                let mut style = plain.clone();
                style.size = size;
                if let Some(c) = colored(class, &[on]) {
                    style.color = c;
                } else if *marked && e.style.color.is_none() {
                    let rgb = self.design.rgb_over(&style.color, on);
                    if contrast(rgb, on) < 4.5 {
                        let [r, g, b] = readable(rgb, &[on]);
                        style.color = Color::rgb(r, g, b);
                    }
                }
                run.style = style;
            }
            self.apply_para(
                &mut para.style,
                &TextStyle {
                    leading: None,
                    ..e.style.clone()
                },
            );
        }

        // As round as the code stays clear of the corners.
        let roundest = inset / 0.293;
        if e.radius
            .is_some_and(|r| r.0.min(frame.w.min(frame.h) / 2.0) > roundest + 0.5)
        {
            self.warn(
                &format!("{path}/radius"),
                format!(
                    "corners this round would cut into the code; they have a radius of {roundest:.0} points"
                ),
                Some("give a larger \"inset\", or a smaller radius"),
            );
        }
        let geometry = match e.radius {
            Some(r) if r.0 > 0.0 && inset > 0.0 => rounded(frame, r.0.min(roundest)),
            Some(_) => Geometry::rect(),
            None if inset > 0.0 => rounded(frame, self.design.tokens.radius * 0.6),
            None => Geometry::rect(),
        };
        let line = e
            .stroke
            .as_ref()
            .map_or(Line::none(), |s| line_of(s, ink.with_alpha(0.4), 1.0));
        let effects = self.finish(&e.finish, frame, path);
        let shape = |name: &str, frame: Rect, geometry, fill, line, effects, text| {
            let mut s = Shape::new(
                name,
                frame,
                ShapeKind::Text(Box::new(TextShape {
                    text,
                    ph: None,
                    inherit_frame: false,
                    geometry,
                    fill: Some(fill),
                    line: Some(line),
                    effects,
                })),
            );
            s.path = path.to_owned();
            s
        };
        let name = "Code";
        if !marked.contains(&true) {
            let edges = crate::draw::text_edges(&geometry, frame);
            text.insets = crate::draw::beyond([inset; 4], edges);
            out.push(shape(name, frame, geometry, fill, line, effects, text));
            return;
        }
        // Marks lie between the box and its text.
        let mut parts = Vec::new();
        let mut blank = |name, frame, geometry, fill, line, effects| {
            let mut s = shape(name, frame, geometry, fill, line, effects, Text::empty());
            s.alt = Some(String::new());
            s.decorative = true;
            parts.push(s);
        };
        blank("Box", frame, geometry, fill, line, effects);
        let mut y = frame.y + inset;
        let mut open: Option<Rect> = None;
        for (para, marked) in text.paras.iter().zip(&marked) {
            let h = paragraph_height(para, inner, &self.fonts);
            if *marked {
                // Lines that follow each other share a mark.
                open = Some(match open {
                    Some(r) => Rect::new(r.x, r.y, r.w, r.h + h),
                    None => Rect::new(frame.x, y, frame.w, h),
                });
            }
            if !*marked && let Some(r) = open.take() {
                blank(
                    "Mark",
                    r,
                    Geometry::rect(),
                    Fill::Solid(marked_fill),
                    Line::none(),
                    None,
                );
            }
            y += h;
        }
        if let Some(r) = open {
            blank(
                "Mark",
                r,
                Geometry::rect(),
                Fill::Solid(marked_fill),
                Line::none(),
                None,
            );
        }
        text.insets = [inset; 4];
        parts.push(shape(
            name,
            frame,
            Geometry::rect(),
            Fill::None,
            Line::none(),
            None,
            text,
        ));
        let part = self.group();
        crate::draw::set_part(&mut parts, part);
        let around = crate::draw::around(&parts).unwrap_or(frame);
        let mut group = Shape::new(name, around, ShapeKind::Group(parts));
        group.path = path.to_owned();
        out.push(group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_moved_until_they_can_be_read() {
        for class in [
            Class::Keyword,
            Class::Text,
            Class::Number,
            Class::Comment,
            Class::Name,
        ] {
            for (dark, back) in [
                (false, [255, 255, 255]),
                (false, [0xE8, 0xE6, 0xDC]),
                (true, [0x0D, 0x12, 0x20]),
                (true, [0x1E, 0x40, 0xAF]),
                (false, [0x80, 0x80, 0x80]),
            ] {
                let c = readable(class.color(dark).unwrap(), &[back]);
                assert!(contrast(c, back) >= 4.5, "{class:?} on {back:?}: {c:?}");
            }
        }
        // On white the colours are used as they are.
        assert_eq!(
            readable([0x3b, 0x5b, 0xb8], &[[255; 3]]),
            [0x3b, 0x5b, 0xb8]
        );
    }
}
