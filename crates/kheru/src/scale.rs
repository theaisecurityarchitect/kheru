//! A group made larger or smaller as a whole: places, text, lines and
//! effects together, as one does with a picture.

use kheru_ooxml::chart::{Chart, DataLabels};
use kheru_ooxml::chartex::TreeChart;
use kheru_ooxml::drawing::{Effects, Line};
use kheru_ooxml::text::RunProps;
use kheru_ooxml::units::Emu;

use crate::curve::Point;
use crate::scene::{Rect, Shape, ShapeKind};
use crate::text::{RunKind, Text};

/// From where a group lies to where it is to lie.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fit {
    from: (f64, f64),
    to: (f64, f64),
    /// The factors across and down.
    by: (f64, f64),
}

impl Fit {
    /// Moves `from` to a corner, where one is given, and to a size. One of
    /// width and height alone keeps the proportions.
    pub(crate) fn new(
        from: Rect,
        (x, y): (Option<f64>, Option<f64>),
        (w, h): (Option<f64>, Option<f64>),
    ) -> Self {
        // What has no width, such as an upright line, gets none.
        let share = |want: Option<f64>, is: f64| want.filter(|_| is > 0.01).map(|w| w / is);
        let (across, down) = (share(w, from.w), share(h, from.h));
        Self {
            from: (from.x, from.y),
            to: (x.unwrap_or(from.x), y.unwrap_or(from.y)),
            by: (
                across.or(down).unwrap_or(1.0),
                down.or(across).unwrap_or(1.0),
            ),
        }
    }

    /// Where a point comes to lie.
    pub(crate) fn at(&self, p: Point) -> Point {
        Point::new(
            self.to.0 + (p.x - self.from.0) * self.by.0,
            self.to.1 + (p.y - self.from.1) * self.by.1,
        )
    }

    /// By how much letters and lines grow: they are never distorted.
    fn size(&self) -> f64 {
        self.by.0.min(self.by.1)
    }

    /// Brings the shapes to their place.
    pub(crate) fn apply(&self, shapes: &mut Vec<Shape>) {
        // The icons in a line of text are laid over it anew.
        shapes.retain(|s| s.rides.is_none());
        let s = self.size();
        for shape in shapes {
            let f = shape.frame;
            let middle = self.at(Point::new(f.x + f.w / 2.0, f.y + f.h / 2.0));
            // What lies on its side is as wide as it is high.
            let side = (shape.rotate.rem_euclid(180.0) - 90.0).abs() < 45.0;
            let (across, down) = if side {
                (self.by.1, self.by.0)
            } else {
                self.by
            };
            let (w, h) = (f.w * across, f.h * down);
            shape.frame = Rect::new(middle.x - w / 2.0, middle.y - h / 2.0, w, h);
            effects(shape.finish.as_mut(), s);
            if let Some(chart) = &mut shape.chart {
                tree(chart, s);
            }
            match &mut shape.kind {
                ShapeKind::Group(inner) => self.apply(inner),
                ShapeKind::Text(t) => {
                    text(&mut t.text, s);
                    line(t.line.as_mut(), s);
                    effects(t.effects.as_mut(), s);
                }
                ShapeKind::Picture(p) => {
                    line(p.line.as_mut(), s);
                    effects(p.effects.as_mut(), s);
                }
                ShapeKind::Line { line: l, .. } => line(Some(l), s),
                ShapeKind::Chart(chart, _) => self::chart(chart, s),
                // A table cannot be part of a group.
                ShapeKind::Table(_) => {}
            }
        }
    }
}

fn length(e: &mut Emu, by: f64) {
    *e = Emu::from_pt(e.0 as f64 / Emu::PER_PT * by);
}

fn line(line: Option<&mut Line>, by: f64) {
    if let Some(width) = line.and_then(|l| l.width.as_mut()) {
        length(width, by);
    }
}

fn effects(effects: Option<&mut Effects>, by: f64) {
    let Some(e) = effects else { return };
    let mut all: Vec<&mut Emu> = Vec::new();
    if let Some(s) = &mut e.shadow {
        all.extend([&mut s.blur, &mut s.distance]);
    }
    if let Some((radius, _)) = &mut e.glow {
        all.push(radius);
    }
    if let Some(r) = &mut e.reflection {
        all.extend([&mut r.blur, &mut r.distance]);
    }
    all.extend(&mut e.soft_edge);
    if let Some(s) = &mut e.space {
        for b in [&mut s.front, &mut s.back].into_iter().flatten() {
            all.extend([&mut b.width, &mut b.height]);
        }
        all.push(&mut s.depth);
        if let Some((width, _)) = &mut s.contour {
            all.push(width);
        }
    }
    all.into_iter().for_each(|l| length(l, by));
}

fn text(text: &mut Text, by: f64) {
    for inset in &mut text.insets {
        *inset *= by;
    }
    for p in &mut text.paras {
        let s = &mut p.style;
        for v in [&mut s.before, &mut s.after, &mut s.margin, &mut s.indent] {
            *v *= by;
        }
        for r in &mut p.runs {
            // The file holds hundredths of a point.
            r.style.size = (r.style.size * by * 100.0).round() / 100.0;
            r.style.tracking *= by;
            if let RunKind::Icon(icon) = &mut r.kind {
                icon.placed = false;
            }
        }
    }
}

fn look(look: &mut RunProps, by: f64) {
    if let Some(size) = &mut look.size {
        *size = (f64::from(*size) * by).round() as i32;
    }
}

fn chart(chart: &mut Chart, by: f64) {
    look(&mut chart.style.text, by);
    look(&mut chart.style.title, by);
    line(Some(&mut chart.style.grid), by);
    line(Some(&mut chart.style.axis), by);
    length(&mut chart.style.line_width, by);
    let labels = |l: &mut Option<DataLabels>| {
        if let Some(text) = l.as_mut().and_then(|l| l.text.as_mut()) {
            look(text, by);
        }
    };
    for plot in &mut chart.plots {
        labels(&mut plot.labels);
        for s in &mut plot.series {
            labels(&mut s.labels);
            if let Some(width) = &mut s.line_width {
                length(width, by);
            }
            effects(s.effects.as_mut(), by);
            for l in s.point_labels.iter_mut().filter_map(|l| l.look.as_mut()) {
                look(l, by);
            }
        }
    }
}

fn tree(chart: &mut TreeChart, by: f64) {
    look(&mut chart.title_look, by);
    look(&mut chart.text, by);
    line(Some(&mut chart.separator), by);
    for l in chart.nodes.iter_mut().filter_map(|n| n.look.as_mut()) {
        look(l, by);
    }
}
