//! Looks at the laid out slides the way a careful reader would: is anything
//! off the slide, on top of something else, too small or too pale to read?

use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::color::{Color, Rgb, contrast};
use kheru_ooxml::drawing::Fill;

use crate::decode::{MAX_PROBLEMS, Problem};
use crate::design::Design;
use crate::scene::{Rect, SceneSlide, Shape, ShapeKind, Work};

/// Text below this size in points is hard to read from the back of a room.
pub const MIN_READABLE_PT: f64 = 10.0;
/// The contrast text needs against its background.
pub const MIN_CONTRAST: f64 = 4.5;
/// The contrast large text (from 18 pt, or bold from 14 pt) needs.
pub const MIN_CONTRAST_LARGE: f64 = 3.0;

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

/// What lies behind the middle of a shape: the fills below it, painted over
/// the background of the slide. `None` when a picture is in the way.
fn backdrop(
    design: &Design,
    slide: &SceneSlide,
    below: &[&Shape],
    own: Option<&Fill>,
    at: Rect,
    work: &Work,
) -> Option<Rgb> {
    if slide.background_picture.is_some() {
        return None;
    }
    let base = match &slide.background {
        Some(fill) => fill_color(fill)?,
        None => design.background(slide.layout),
    };
    let mut rgb = design.rgb(&base);
    let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
    let decor = design
        .layouts
        .get(slide.layout)
        .map(|l| l.decor.as_slice())
        .unwrap_or_default();
    for shape in decor.iter().chain(below.iter().copied()) {
        if !shape.covers(cx, cy, work) {
            continue;
        }
        match &shape.kind {
            ShapeKind::Text(t) => match &t.fill {
                Some(Fill::None) | None => {}
                Some(fill) => rgb = design.rgb_over(&fill_color(fill)?, rgb),
            },
            ShapeKind::Picture(_) => return None,
            _ => {}
        }
    }
    match own {
        Some(Fill::None) | None => Some(rgb),
        Some(fill) => Some(design.rgb_over(&fill_color(fill)?, rgb)),
    }
}

/// Checks one slide and adds what it finds to `out`.
pub fn slide(design: &Design, slide: &SceneSlide, out: &mut Vec<Problem>) {
    let (width, height) = (design.size.width, design.size.height);
    // Looked at once per shape, not once per pair of shapes.
    // Groups are looked into: what counts is what they hold.
    let mut shapes: Vec<&Shape> = Vec::new();
    crate::scene::flat(&slide.shapes, &mut shapes);
    let solid: Vec<bool> = shapes
        .iter()
        .map(|s| has_content(s) && !s.decorative && !s.unseen)
        .collect();
    // The smallest text of each element that has text too small to read.
    let mut small: BTreeMap<&str, f64> = BTreeMap::new();
    // Likewise the text that stands out least from its background.
    let mut faint: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    let mut covering: BTreeSet<&str> = BTreeSet::new();
    // An icon and its background leave the slide together.
    let mut beyond: BTreeSet<&str> = BTreeSet::new();
    let work = Work::new();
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
        let f = shape.frame;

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
            && (f.x < -0.5 || f.y < -0.5 || f.right() > width + 0.5 || f.bottom() > height + 0.5)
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
            for (other, _) in shapes[..i].iter().zip(&solid).filter(|(_, s)| **s) {
                if shape.part_of.is_some() && shape.part_of == other.part_of {
                    continue;
                }
                let smaller = (f.w * f.h).min(other.frame.w * other.frame.h);
                if smaller > 0.0
                    && f.overlap(&other.frame) > smaller * 0.1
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
            && let Some(back) = backdrop(design, slide, &shapes[..i], None, f, &work)
        {
            let ratio = contrast(design.rgb_over(color, back), back);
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
        let Some(back) = backdrop(design, slide, &shapes[..i], t.fill.as_ref(), f, &work) else {
            continue;
        };
        let mut worst: Option<(f64, f64)> = None;
        // The lines of program code lie on marks of their own.
        let by_line = t.text.paras.iter().any(|p| p.style.exact);
        let fonts = design.fonts();
        let mut top = f.y + t.text.insets[1];
        for para in &t.text.paras {
            let mut back = back;
            if by_line {
                let wide = (f.w - t.text.insets[0] - t.text.insets[2]).max(1.0);
                let h = crate::text::paragraph_height(para, wide, &fonts);
                let at = Rect::new(f.x, top, f.w, h);
                top += h;
                if let Some(b) = backdrop(design, slide, &shapes[..i], t.fill.as_ref(), at, &work) {
                    back = b;
                }
            }
            for run in &para.runs {
                if run.text.trim().is_empty() {
                    continue;
                }
                let s = &run.style;
                let back = match &s.highlight {
                    Some(h) => design.rgb_over(h, back),
                    None => back,
                };
                let mut ratio = contrast(design.rgb_over(&s.color, back), back);
                if let crate::text::RunKind::Math(f) = &run.kind {
                    for c in f.colors() {
                        ratio = ratio.min(contrast(design.rgb_over(&c, back), back));
                    }
                }
                let large = s.size >= 18.0 || (s.bold && s.size >= 14.0);
                let need = if large {
                    MIN_CONTRAST_LARGE
                } else {
                    MIN_CONTRAST
                };
                if ratio < need - 0.05 && worst.is_none_or(|(r, _)| ratio < r) {
                    worst = Some((ratio, need));
                }
            }
        }
        if let Some((ratio, need)) = worst {
            let least = faint.entry(path).or_insert((ratio, need));
            if ratio < least.0 {
                *least = (ratio, need);
            }
        }
    }
    for (path, (ratio, need)) in faint {
        push(
            out,
            path,
            format!(
                "text has a contrast of {ratio:.1} to 1 against its background; {need:.1} to 1 is the least"
            ),
            "use a darker or lighter colour for the text",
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
            } else if path.ends_with("/source") || path.ends_with("/diagram") {
                "give the diagram more room, shorten its labels, or split it over several slides; a flowchart can also run the other way (LR or TB)"
            } else {
                "shorten the text or split the slide"
            },
        );
    }
}
