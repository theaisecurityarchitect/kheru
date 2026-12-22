//! Icons in a line of text.
//!
//! PowerPoint knows no drawing that stands in a line like a letter. So the
//! line keeps a gap, a space of the right width, and the icon is a shape of
//! its own that is laid over the gap. For that the lines are broken here as
//! [`crate::text::measure`] does it, and every line gets a height in points,
//! so that all programs put it in the same place.

use crate::draw::icon_color;
use crate::layout::Builder;
use crate::model::{Align, Icon, VAlign};
use crate::scene::{Rect, Shape, ShapeKind};
use crate::text::{Fonts, Para, RunKind, Text, char_advance, is_measured_exactly, line_height};

/// How wide the gap for an icon is, in sizes of the text.
pub(crate) const GAP: f64 = 1.16;
/// How large the icon in it is.
const SIDE: f64 = 0.98;
/// How far above the baseline its middle is: that of the capital letters.
const MIDDLE: f64 = 0.36;
/// The space between two columns of a text, as `to_body` writes it.
const BETWEEN: f64 = 12.0;

/// An icon in a line of text.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineIcon {
    /// Which one.
    pub icon: Icon,
    /// What it says to people who cannot see it.
    pub alt: Option<String>,
    /// The place in the document.
    pub path: String,
    /// Whether the shape for it is there.
    pub placed: bool,
}

/// Something that stands in a line.
struct Piece {
    wide: f64,
    size: f64,
    /// The height of a line and how far its baseline is below the top, for
    /// the letters of this piece.
    tall: (f64, f64),
    /// A space is dropped at the end of a line.
    space: bool,
    /// A line may end after it.
    ends: bool,
    /// The line ends here.
    hard: bool,
    /// The run, if it is an icon.
    icon: Option<usize>,
}

/// Where an icon stands in the room of a text: the run it is, its middle,
/// its size, and whether that is sure.
struct Spot {
    para: usize,
    run: usize,
    x: f64,
    y: f64,
    side: f64,
    sure: bool,
}

fn pieces(para: &Para, fonts: &Fonts) -> Vec<Piece> {
    let mut out = Vec::new();
    for (r, run) in para.runs.iter().enumerate() {
        let size = run.style.size;
        let family = fonts.family(&run.style.font);
        let (line, base) = kheru_view::line_of(family);
        let piece = |wide: f64| Piece {
            wide,
            size,
            tall: (size * line, size * base),
            space: false,
            ends: false,
            hard: false,
            icon: None,
        };
        match &run.kind {
            RunKind::Break => out.push(Piece {
                hard: true,
                ..piece(0.0)
            }),
            RunKind::Icon(_) => out.push(Piece {
                icon: Some(r),
                ..piece(GAP * size)
            }),
            RunKind::Math(f) => {
                let last = f.pieces.len().saturating_sub(1);
                out.extend(f.pieces.iter().enumerate().map(|(i, w)| Piece {
                    ends: i < last,
                    ..piece(w * size)
                }));
            }
            RunKind::Text | RunKind::SlideNumber | RunKind::Date(_) => {
                for c in run.text.chars() {
                    let wide = char_advance(fonts, &run.style, c);
                    out.push(Piece {
                        space: matches!(c, ' ' | '\t'),
                        hard: matches!(c, '\n' | '\u{000B}'),
                        ends: matches!(c, '-' | '\u{2013}' | '/')
                            || (c as u32) >= 0x2E80 && wide >= size * 0.99,
                        ..piece(wide)
                    });
                }
            }
        }
    }
    out
}

/// The lines of a paragraph as stretches of its pieces.
fn lines(pieces: &[Piece], first: f64, other: f64) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut begin = 0;
    // What the line holds up to where it may end, with the spaces.
    let (mut x, mut i) = (0.0, 0);
    while i < pieces.len() {
        let room = if out.is_empty() { first } else { other };
        let p = &pieces[i];
        if p.hard {
            out.push((begin, i + 1));
            (begin, x) = (i + 1, 0.0);
            i += 1;
            continue;
        }
        if p.space {
            x += p.wide;
            i += 1;
            continue;
        }
        // A word up to where a line may end.
        let mut end = i;
        let mut wide = 0.0;
        while let Some(q) = pieces.get(end).filter(|q| !q.space && !q.hard) {
            wide += q.wide;
            end += 1;
            if q.ends {
                break;
            }
        }
        if i > begin && x + wide > room {
            out.push((begin, i));
            (begin, x) = (i, 0.0);
            continue;
        }
        if wide > room {
            // A word longer than a line is broken where it is full.
            for (k, p) in pieces.iter().enumerate().take(end).skip(i) {
                let room = if out.is_empty() { first } else { other };
                if k > begin && x + p.wide > room {
                    out.push((begin, k));
                    (begin, x) = (k, 0.0);
                }
                x += p.wide;
            }
        } else {
            x += wide;
        }
        i = end;
    }
    if begin < pieces.len() || out.is_empty() || pieces.last().is_some_and(|p| p.hard) {
        out.push((begin, pieces.len()));
    }
    out
}

/// Finds the place of every icon in a text that fills a room.
fn spots(text: &Text, room: Rect, fonts: &Fonts) -> Vec<Spot> {
    let columns = f64::from(text.columns.max(1));
    let wide = if columns > 1.0 {
        ((room.w - (columns - 1.0) * BETWEEN) / columns).max(1.0)
    } else {
        room.w
    };
    // The lines one below the other, as if there were one column.
    struct Line {
        before: f64,
        height: f64,
        spots: Vec<(usize, usize, f64, f64, f64, bool)>,
    }
    let mut all: Vec<Line> = Vec::new();
    for (n, para) in text.paras.iter().enumerate() {
        let style = &para.style;
        let pieces = pieces(para, fonts);
        let avail = (wide - style.margin).max(1.0);
        let indent = style.indent.max(0.0);
        let first = (avail - indent).max(1.0);
        let (first, other) = if text.wrap {
            (first, avail)
        } else {
            (f64::INFINITY, f64::INFINITY)
        };
        let height = line_height(para.largest()) * style.leading;
        let broken = lines(&pieces, first, other);
        let count = broken.len();
        for (l, (from, to)) in broken.into_iter().enumerate() {
            let line = &pieces[from..to];
            let last = line.iter().rposition(|p| !p.space && !p.hard);
            let solid = last.map_or(0, |i| i + 1);
            let full: f64 = line[..solid].iter().map(|p| p.wide).sum();
            let free = avail - full - if l == 0 { indent } else { 0.0 };
            let gaps = line[..solid].iter().filter(|p| p.space).count();
            let ends = l + 1 == count || line.last().is_some_and(|p| p.hard);
            let stretch = if style.align == Align::Justify && !ends && gaps > 0 && free > 0.0 {
                free / gaps as f64
            } else {
                0.0
            };
            let full = full + stretch * gaps as f64;
            let indent = if l == 0 { indent } else { 0.0 };
            // Text from the right to the left has its margin at the right.
            let start = match style.align {
                Align::Center => free / 2.0,
                Align::Right => free,
                Align::Justify if style.rtl && stretch == 0.0 => free,
                Align::Left | Align::Justify => 0.0,
            } + if style.rtl {
                0.0
            } else {
                style.margin + indent
            };
            let (mut tall, mut up) = (0.0_f64, 0.0_f64);
            for p in line {
                tall = tall.max(p.tall.0);
                up = up.max(p.tall.1);
            }
            // As PowerPoint does it with lines of a height in points.
            let base = up + (height - tall) * 0.8;
            let mut x = 0.0;
            let mut found = Vec::new();
            for (k, p) in line.iter().enumerate() {
                if let Some(run) = p.icon {
                    let along = x + p.wide / 2.0;
                    let at = start + if style.rtl { full - along } else { along };
                    let sure =
                        k == 0 && !style.rtl && matches!(style.align, Align::Left | Align::Justify);
                    found.push((n, run, at, base - MIDDLE * p.size, SIDE * p.size, sure));
                }
                x += p.wide + if p.space { stretch } else { 0.0 };
            }
            all.push(Line {
                before: if l == 0 && n > 0 { style.before } else { 0.0 },
                height: height
                    + if l + 1 == count && n + 1 < text.paras.len() {
                        style.after
                    } else {
                        0.0
                    },
                spots: found,
            });
        }
    }
    // From one column to the next, where there are several.
    let many = usize::from(text.columns.max(1));
    let mut starts = vec![0usize];
    let mut high = vec![0.0_f64];
    for (i, line) in all.iter().enumerate() {
        let h = line.before + line.height;
        let used = high.last().copied().unwrap_or(0.0);
        if starts.len() < many && used > 0.0 && used + h > room.h + 0.5 {
            starts.push(i);
            high.push(line.height);
        } else if let Some(t) = high.last_mut() {
            *t += h;
        }
    }
    let used = high.iter().copied().fold(0.0, f64::max);
    let begin = room.y
        + match text.anchor {
            VAlign::Top => 0.0,
            VAlign::Middle => (room.h - used) / 2.0,
            VAlign::Bottom => room.h - used,
        };
    let mut out = Vec::new();
    let (mut column, mut y) = (0usize, begin);
    for (i, line) in all.iter().enumerate() {
        if starts.get(column + 1) == Some(&i) {
            column += 1;
            y = begin;
        } else {
            y += line.before;
        }
        let x = room.x + column as f64 * (wide + BETWEEN);
        out.extend(
            line.spots
                .iter()
                .map(|&(para, run, at, up, side, sure)| Spot {
                    para,
                    run,
                    x: x + at,
                    y: y + up,
                    side,
                    sure,
                }),
        );
        y += line.height;
    }
    out
}

fn has_open(text: &Text) -> bool {
    text.paras
        .iter()
        .flat_map(|p| &p.runs)
        .any(|r| matches!(&r.kind, RunKind::Icon(i) if !i.placed))
}

impl Builder<'_> {
    /// Lays the icons over the gaps the texts of the shapes from `from` on
    /// keep for them. What is done stays done.
    pub(crate) fn place_icons(&mut self, shapes: &mut Vec<Shape>, from: usize) {
        let mut i = from;
        while i < shapes.len() {
            let shape = &mut shapes[i];
            i += 1;
            if let ShapeKind::Group(inner) = &mut shape.kind {
                self.place_icons(inner, 0);
                continue;
            }
            let more = self.icons_over(shape);
            if more.is_empty() {
                continue;
            }
            let count = more.len();
            let host = &shapes[i - 1];
            let (part, item) = (host.part_of, host.item);
            let more = more.into_iter().map(|mut s| {
                (s.part_of, s.item) = (part, item);
                s
            });
            shapes.splice(i..i, more);
            i += count;
        }
    }

    /// The icons of the texts of one shape.
    fn icons_over(&mut self, shape: &mut Shape) -> Vec<Shape> {
        let mut out = Vec::new();
        let frame = shape.frame;
        match &mut shape.kind {
            ShapeKind::Text(t) if has_open(&t.text) => {
                let mut within = crate::draw::text_room(&t.geometry, frame);
                // Mirrored, the room is on the other side; the text in it
                // stays as it is.
                if shape.flip.0 {
                    within.x = frame.x + frame.right() - within.right();
                }
                if shape.flip.1 {
                    within.y = frame.y + frame.bottom() - within.bottom();
                }
                self.icons_in(&mut t.text, within, &mut out);
            }
            ShapeKind::Table(t) if t.rows.iter().any(|r| r.1.iter().any(|c| has_open(&c.text))) => {
                let heights: Vec<f64> = t.rows.iter().map(|r| r.0).collect();
                let mut y = frame.y;
                for (r, row) in t.rows.iter_mut().enumerate() {
                    let mut x = frame.x;
                    for (c, cell) in row.1.iter_mut().enumerate() {
                        let span = |all: &[f64], at: usize, n: u32| -> f64 {
                            all.iter().skip(at).take(n.max(1) as usize).sum()
                        };
                        let room = Rect::new(
                            x,
                            y,
                            span(&t.columns, c, cell.colspan),
                            span(&heights, r, cell.rowspan),
                        );
                        if has_open(&cell.text) {
                            self.icons_in(&mut cell.text, room, &mut out);
                        }
                        x += t.columns.get(c).copied().unwrap_or(0.0);
                    }
                    y += row.0;
                }
            }
            _ => return out,
        }
        // A shape that is turned takes them along.
        let turn = shape.rotate;
        if turn != 0.0 && matches!(shape.kind, ShapeKind::Text(_)) {
            let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
            let (sin, cos) = turn.to_radians().sin_cos();
            for s in &mut out {
                let f = &mut s.frame;
                let (dx, dy) = (f.x + f.w / 2.0 - cx, f.y + f.h / 2.0 - cy);
                f.x = cx + dx * cos - dy * sin - f.w / 2.0;
                f.y = cy + dx * sin + dy * cos - f.h / 2.0;
                s.rotate = turn.rem_euclid(360.0);
            }
        }
        for s in &mut out {
            s.unseen = shape.unseen;
        }
        out
    }

    /// The icons of one text. `frame` is the room of the text with its
    /// insets.
    fn icons_in(&mut self, text: &mut Text, frame: Rect, out: &mut Vec<Shape>) {
        let [left, top, right, bottom] = text.insets;
        let room = Rect::new(
            frame.x + left,
            frame.y + top,
            (frame.w - left - right).max(1.0),
            frame.h - top - bottom,
        );
        for p in &mut text.paras {
            p.style.exact = true;
        }
        let fonts = self.fonts.clone();
        let mut guessed = None;
        for spot in spots(text, room, &fonts) {
            let para = &mut text.paras[spot.para];
            // What stands before the icon decides where it is.
            let known = spot.sure
                || para
                    .runs
                    .iter()
                    .all(|r| is_measured_exactly(fonts.family(&r.style.font), &r.text));
            let run = &mut para.runs[spot.run];
            let color = run.style.color;
            let family = fonts.family(&run.style.font).to_owned();
            let RunKind::Icon(icon) = &mut run.kind else {
                continue;
            };
            if icon.placed {
                continue;
            }
            icon.placed = true;
            let icon = icon.clone();
            if !known && guessed.is_none() {
                guessed = Some((icon.path.clone(), family));
            }
            let side = spot.side;
            let square = Rect::new(spot.x - side / 2.0, spot.y - side / 2.0, side, side);
            let Some(mut shape) = self.icon(icon.icon, square, color, None, &icon.path) else {
                continue;
            };
            shape.name = crate::riders::NAME.to_owned();
            shape.rides = Some(spot.para as u32);
            if let Some(alt) = self
                .described(icon.alt.as_deref(), &icon.path)
                .filter(|a| !a.is_empty())
            {
                shape.alt = Some(alt);
                shape.decorative = false;
            }
            out.push(shape);
        }
        if let Some((path, family)) = guessed {
            self.warn(
                &path,
                format!(
                    "how wide \"{family}\" runs is only estimated, so the icon may stand a little beside its gap"
                ),
                Some("an icon at the start of a line that is aligned left always fits; elsewhere look at the slide, or use Arial"),
            );
        }
    }
}

/// Gives the icons of a text its colour again, after that was changed.
pub(crate) fn follow(text: &Text, icons: &mut [Shape]) {
    let runs = text.paras.iter().flat_map(|p| &p.runs);
    let own = runs.filter(|r| matches!(&r.kind, RunKind::Icon(i) if i.placed));
    for (run, shape) in own.zip(icons) {
        icon_color(shape, run.style.color);
    }
}
