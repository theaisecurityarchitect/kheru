//! Sunbursts and treemaps: parts that are made of parts.
//!
//! In the file they are charts of PowerPoint with their data. The same
//! picture is drawn with shapes for programs that do not know these kinds,
//! and the checks look at that drawing.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use kheru_ooxml::chartex::{MAX_LEVELS, Node, TreeChart, TreeKind};
use kheru_ooxml::color::{Color, ColorBase, SchemeColor, contrast};
use kheru_ooxml::drawing::{Fill, Geometry, Line, MID_SITES, Path, PathCommand};
use kheru_ooxml::text::RunProps;
use kheru_ooxml::units::Emu;

use crate::bridge::usual_format;
use crate::layout::Builder;
use crate::model::{Align, ChartEl, ChartKind, Fit, Inline, LabelPos, LegendPos, TreeNode, VAlign};
use crate::parts::is_number_format;
use crate::scene::{Rect, Shape, ShapeKind, TextShape};
use crate::text::Text;

/// The most parts of one chart: more than that nobody can tell apart.
const MAX_PARTS: usize = 500;
/// How many parts are named in one message.
const TOLD: usize = 5;
/// The contrast labels have at least.
const READS: f64 = 4.5;
/// The colours of labels.
const LIGHT: [u8; 3] = [255, 255, 255];
const DARK: [u8; 3] = [17, 24, 39];
/// The room between a label and the edge of its part, in points.
const EDGE: f64 = 4.0;

/// A part, with what was worked out for it.
struct Part {
    level: usize,
    name: String,
    /// What the author gave a part that is not made of others.
    value: Option<f64>,
    /// Its size, also if it is made of others.
    sum: f64,
    /// The colour the author gave it or a part above it, and on which level.
    own: Option<(Color, usize)>,
    /// Which of the first level it belongs to.
    branch: usize,
    parent: Option<usize>,
    color: Color,
    ink: Color,
    /// Where a treemap draws it.
    place: Rect,
    /// Whether its label is shown.
    labelled: bool,
}

/// What a chart that stands in a file already gives the new one.
#[derive(Default)]
pub(crate) struct Kept {
    /// The colours of its parts, by the names that lead to them.
    pub colors: HashMap<Vec<String>, Color>,
    /// The colours of the theme its branches have.
    pub taken: HashSet<ColorBase>,
}

/// The names that lead to a part.
fn way(parts: &[Part], of: usize) -> Vec<String> {
    let mut names = vec![parts[of].name.clone()];
    let mut at = of;
    while let Some(above) = parts[at].parent {
        names.push(parts[above].name.clone());
        at = above;
    }
    names.reverse();
    names
}

/// A colour between a palette colour and white.
fn paler(c: Color, by: f64) -> Color {
    let full = 100_000.0;
    let keep = f64::from(c.lum_mod.unwrap_or(100_000)) / full;
    let add = f64::from(c.lum_off.unwrap_or(0)) / full;
    let share = |v: f64| (v.clamp(0.0, 1.0) * full).round() as u32;
    Color {
        lum_mod: Some(share(keep * (1.0 - by))),
        lum_off: Some(share(add * (1.0 - by) + by)),
        ..c
    }
}

/// Puts rectangles of the given sizes into a room, as close to squares as
/// they can be. The sizes fall from the first to the last.
fn squares(sizes: &[f64], room: Rect) -> Vec<Rect> {
    let total: f64 = sizes.iter().sum();
    let mut out = Vec::with_capacity(sizes.len());
    if total <= 0.0 || room.w <= 0.0 || room.h <= 0.0 {
        return vec![Rect::new(room.x, room.y, 0.0, 0.0); sizes.len()];
    }
    let scale = room.w * room.h / total;
    let mut left = room;
    let mut at = 0;
    while at < sizes.len() {
        let short = left.w.min(left.h).max(1e-9);
        // A row grows as long as its worst part becomes better.
        let worst = |sum: f64, most: f64, least: f64| {
            let deep = sum / short;
            let (long, thin) = (most / deep, least / deep);
            (long / deep)
                .max(deep / long)
                .max(thin / deep)
                .max(deep / thin.max(1e-9))
        };
        let first = sizes[at] * scale;
        let (mut sum, mut end) = (first, at + 1);
        while end < sizes.len() {
            let next = sizes[end] * scale;
            if worst(sum + next, first, next) > worst(sum, first, sizes[end - 1] * scale) {
                break;
            }
            sum += next;
            end += 1;
        }
        let deep = sum / short;
        let upright = left.w >= left.h;
        let mut along = 0.0;
        for size in &sizes[at..end] {
            let long = size * scale / deep.max(1e-9);
            out.push(if upright {
                Rect::new(left.x, left.y + along, deep, long)
            } else {
                Rect::new(left.x + along, left.y, long, deep)
            });
            along += long;
        }
        left = if upright {
            Rect::new(left.x + deep, left.y, (left.w - deep).max(0.0), left.h)
        } else {
            Rect::new(left.x, left.y + deep, left.w, (left.h - deep).max(0.0))
        };
        at = end;
    }
    out
}

/// A piece of a ring around `middle`, from one angle to another, clockwise
/// from the top. Returns its frame and its outline.
fn wedge(middle: (f64, f64), inner: f64, outer: f64, from: f64, to: f64) -> (Rect, Geometry) {
    let at = |r: f64, a: f64| (middle.0 + r * a.sin(), middle.1 - r * a.cos());
    let mut edge = vec![
        at(outer, from),
        at(outer, to),
        at(inner, from),
        at(inner, to),
    ];
    for quarter in 0..=4 {
        let a = f64::from(quarter) * PI / 2.0;
        if a > from && a < to {
            edge.push(at(outer, a));
            edge.push(at(inner, a));
        }
    }
    let low = edge
        .iter()
        .fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let high = edge
        .iter()
        .fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    let frame = Rect::new(
        low.0,
        low.1,
        (high.0 - low.0).max(0.01),
        (high.1 - low.1).max(0.01),
    );
    let unit = |p: (f64, f64)| (Emu::from_pt(p.0 - frame.x).0, Emu::from_pt(p.1 - frame.y).0);
    // Curves of up to an eighth of the circle follow it closely.
    let steps = ((to - from) / (PI / 4.0)).ceil().max(1.0) as usize;
    let arc = |r: f64, a: f64, b: f64| -> Vec<PathCommand> {
        let swing = (b - a) / steps as f64;
        let pull = 4.0 / 3.0 * (swing / 4.0).tan() * r;
        (0..steps)
            .map(|i| {
                let (s, e) = (a + swing * i as f64, a + swing * (i + 1) as f64);
                let (p, q) = (at(r, s), at(r, e));
                let c = unit((p.0 + pull * s.cos(), p.1 + pull * s.sin()));
                let d = unit((q.0 - pull * e.cos(), q.1 - pull * e.sin()));
                let q = unit(q);
                PathCommand::CubicTo(c.0, c.1, d.0, d.1, q.0, q.1)
            })
            .collect()
    };
    let (start, turn) = (unit(at(outer, from)), unit(at(inner, to)));
    let mut commands = vec![PathCommand::MoveTo(start.0, start.1)];
    commands.extend(arc(outer, from, to));
    commands.push(PathCommand::LineTo(turn.0, turn.1));
    commands.extend(arc(inner, to, from));
    commands.push(PathCommand::Close);
    let path = Path {
        w: Emu::from_pt(frame.w).0.max(1),
        h: Emu::from_pt(frame.h).0.max(1),
        fill: true,
        stroke: true,
        commands,
    };
    (frame, Geometry::Custom(vec![path], MID_SITES))
}

/// How many lines a text needs in a width, or nothing if a word is wider.
fn lines(text: &str, width: f64, measure: &dyn Fn(&str) -> f64) -> Option<usize> {
    let (mut count, mut at) = (1, 0.0);
    let space = measure(" ");
    for word in text.split_whitespace() {
        let long = measure(word);
        if long > width {
            return None;
        }
        if at > 0.0 && at + space + long > width {
            count += 1;
            at = long;
        } else {
            at += long + if at > 0.0 { space } else { 0.0 };
        }
    }
    Some(count)
}

impl Builder<'_> {
    /// Lists the parts, each before those it is made of, the largest first.
    /// Returns the sum of the parts listed.
    fn gather(
        &mut self,
        nodes: &[TreeNode],
        above: Option<usize>,
        path: &str,
        out: &mut Vec<Part>,
    ) -> Option<f64> {
        let level = above.map_or(0, |a| out[a].level + 1);
        if level >= MAX_LEVELS {
            self.error(
                path,
                format!("the parts go more than {MAX_LEVELS} levels deep"),
                None,
            );
            return None;
        }
        let mut names = HashSet::new();
        let mut made: Vec<(f64, Vec<Part>)> = Vec::new();
        let mut total = 0.0;
        for (i, node) in nodes.iter().enumerate() {
            let at = format!("{path}/{i}");
            let name = node.name.trim();
            if name.is_empty() {
                self.error(&format!("{at}/name"), "the part has no name", None);
                return None;
            }
            if name.chars().count() > self.limits.max_chart_label_chars {
                self.error(
                    &format!("{at}/name"),
                    format!(
                        "the name of a part has up to {} characters",
                        self.limits.max_chart_label_chars
                    ),
                    None,
                );
                return None;
            }
            if !names.insert(name) {
                self.error(
                    &format!("{at}/name"),
                    "another part beside it has the same name",
                    Some("put them together, or give each a name of its own"),
                );
                return None;
            }
            let own = node
                .color
                .as_ref()
                .map(|c| (c.0, level))
                .or_else(|| above.and_then(|a| out[a].own));
            let mut sub = vec![Part {
                level,
                name: name.to_owned(),
                value: None,
                sum: 0.0,
                own,
                branch: 0,
                parent: None,
                color: Color::rgb(0, 0, 0),
                ink: Color::rgb(0, 0, 0),
                place: Rect::default(),
                labelled: false,
            }];
            let sum = if node.children.is_empty() {
                match node.value {
                    Some(v) if v.is_finite() && v > 0.0 && v <= 1e300 / MAX_PARTS as f64 => {
                        sub[0].value = Some(v);
                        v
                    }
                    Some(_) => {
                        self.error(
                            &format!("{at}/value"),
                            "the size of a part is a number above zero",
                            Some("leave out what is zero; what is below zero shows in a \"bar\" chart"),
                        );
                        return None;
                    }
                    None => {
                        self.error(
                            &at,
                            "the part has neither a \"value\" nor \"children\"",
                            None,
                        );
                        return None;
                    }
                }
            } else {
                let sum =
                    self.gather(&node.children, Some(0), &format!("{at}/children"), &mut sub)?;
                if let Some(v) = node.value
                    && (v - sum).abs() > sum.abs() * 1e-9
                {
                    self.error(
                        &format!("{at}/value"),
                        format!("the part is given as {v}, but its children add up to {sum}"),
                        Some("leave out \"value\" where there are \"children\""),
                    );
                    return None;
                }
                sum
            };
            sub[0].sum = sum;
            total += sum;
            made.push((sum, sub));
            let all: usize = out.len() + made.iter().map(|m| m.1.len()).sum::<usize>();
            if all > MAX_PARTS.min(self.limits.max_chart_points) {
                self.error(
                    path,
                    format!(
                        "a chart has up to {} parts in all",
                        MAX_PARTS.min(self.limits.max_chart_points)
                    ),
                    Some("put the small ones together"),
                );
                return None;
            }
        }
        // PowerPoint sorts them as well.
        made.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, sub) in made {
            let shift = out.len();
            for (i, mut part) in sub.into_iter().enumerate() {
                part.parent = if i == 0 {
                    above
                } else {
                    part.parent.map(|p| p + shift)
                };
                out.push(part);
            }
        }
        Some(total)
    }

    /// Gives the parts their colours and those of their labels.
    fn color_parts(
        &mut self,
        e: &ChartEl,
        parts: &mut [Part],
        ink: Color,
        kept: &Kept,
        path: &str,
    ) -> Color {
        let mut palette = self.design.chart_style(ink).palette;
        if !e.colors.is_empty() {
            palette = e.colors.iter().map(|p| p.0).collect();
        }
        let fresh: Vec<Color> = palette
            .iter()
            .filter(|c| !kept.taken.contains(&c.base))
            .copied()
            .collect();
        if !fresh.is_empty() {
            palette = fresh;
        }
        // What was there keeps its colour; what is new beside it takes the
        // same.
        let old: Vec<Option<Color>> = (0..parts.len())
            .map(|i| kept.colors.get(&way(parts, i)).copied())
            .collect();
        let wanted: HashSet<&str> = e
            .highlight
            .0
            .iter()
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
            .collect();
        let known: HashSet<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        for name in wanted.iter().filter(|n| !known.contains(*n)).take(TOLD) {
            let short: String = name.chars().take(80).collect();
            self.warn(
                &format!("{path}/highlight"),
                format!("the chart has no part \"{short}\""),
                crate::decode::closest(name, known.iter().copied())
                    .map(|c| format!("did you mean \"{c}\"?"))
                    .as_deref(),
            );
        }
        let any = wanted.iter().any(|w| known.contains(w));
        let back = self.ground_rgb();
        let mut chosen = vec![false; parts.len()];
        let mut branch = 0;
        for i in 0..parts.len() {
            let level = parts[i].level;
            chosen[i] = wanted.contains(parts[i].name.as_str())
                || parts[i].parent.is_some_and(|p| chosen[p]);
            if level == 0 {
                parts[i].branch = branch;
                branch += usize::from(old[i].is_none());
            } else if let Some(p) = parts[i].parent {
                parts[i].branch = parts[p].branch;
            }
        }
        if !kept.colors.is_empty() {
            // The first of the parts already there, by its branch and level.
            let mut beside: HashMap<(usize, usize), Color> = HashMap::new();
            let mut root = 0;
            let mut roots = Vec::with_capacity(parts.len());
            for (i, part) in parts.iter().enumerate() {
                if part.level == 0 {
                    root = i;
                }
                roots.push(root);
                if let Some(c) = old[i] {
                    beside.entry((root, part.level)).or_insert(c);
                }
            }
            for i in 0..parts.len() {
                let level = parts[i].level;
                if parts[i].own.is_none() {
                    parts[i].own = (0..=level)
                        .rev()
                        .find_map(|l| beside.get(&(roots[i], l)).map(|c| (*c, l)));
                }
            }
        }
        let sunburst = e.kind == ChartKind::Sunburst;
        let grey = self.aside(ink, 0);
        // Further out a ring is paler; rectangles keep the colour of their
        // branch.
        let pale = |depth: usize| {
            if sunburst {
                1.0 - 0.76f64.powi(depth as i32)
            } else {
                0.0
            }
        };
        let wish = |i: usize, ink: [u8; 3]| -> (Color, f64) {
            let p: &Part = &parts[i];
            let usual = match p.own {
                Some((c, from)) => paler(c, pale(p.level - from)),
                None if any && !chosen[i] => paler(grey, pale(p.level) * 0.6),
                None => paler(palette[p.branch % palette.len()], pale(p.level)),
            };
            let light = ink[0] > 128;
            let reads = |c: &Color| contrast(ink, self.design.rgb_over(c, back)) >= READS;
            if let Some(c) = old[i] {
                return (c, if reads(&c) { 0.0 } else { 1.0 });
            }
            // The heading of a branch is told apart from its parts.
            let usual = match (!sunburst && p.level == 0 && p.value.is_none(), light) {
                (false, _) => usual,
                (true, true) => Color {
                    shade: Some(80_000),
                    ..usual
                },
                (true, false) => paler(usual, 0.35),
            };
            if reads(&usual) {
                return (usual, 0.0);
            }
            // What the author chose stays as it is.
            if p.own.is_some_and(|o| o.1 == p.level) {
                return (usual, 1.0);
            }
            for step in 1..=16 {
                let by = f64::from(step) * 0.05;
                let moved = if light {
                    let full = f64::from(usual.shade.unwrap_or(100_000));
                    Color {
                        shade: Some((full * (1.0 - by)).round() as u32),
                        ..usual
                    }
                } else {
                    paler(usual, by)
                };
                if reads(&moved) {
                    return (moved, by);
                }
            }
            (usual, 1.0)
        };
        // One colour for all labels, as PowerPoint has trouble with more:
        // the one for which the colours of the parts move the least.
        let cost = |ink| -> f64 { (0..parts.len()).map(|i| wish(i, ink).1).sum() };
        let all = if cost(LIGHT) <= cost(DARK) {
            LIGHT
        } else {
            DARK
        };
        let colors: Vec<Color> = (0..parts.len()).map(|i| wish(i, all).0).collect();
        for (part, color) in parts.iter_mut().zip(colors) {
            let on = self.design.rgb_over(&color, back);
            // Only on a colour of the author's another one may read better.
            let other = if all == LIGHT { DARK } else { LIGHT };
            let own = contrast(all, on) < READS && contrast(other, on) > contrast(all, on);
            let [r, g, b] = if own { other } else { all };
            part.color = color;
            part.ink = Color::rgb(r, g, b);
        }
        let [r, g, b] = all;
        Color::rgb(r, g, b)
    }

    /// A sunburst or a treemap. `kept` is what a chart in a file that is
    /// changed has already.
    pub(crate) fn tree(
        &mut self,
        e: &ChartEl,
        (frame, ink): (Rect, Color),
        kept: &Kept,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let sunburst = e.kind == ChartKind::Sunburst;
        let word = e.kind.as_str();
        if e.tree.is_empty() {
            self.error(
                &format!("{path}/tree"),
                format!("a {word} needs its parts in \"tree\""),
                Some(
                    "\"tree\" is a list such as [{\"name\": \"Europe\", \"children\": [{\"name\": \"Spain\", \"value\": 6}]}]",
                ),
            );
            return;
        }
        let label = e.labels.0.as_ref();
        self.unused(
            word,
            path,
            &[
                ("series", !e.series.is_empty()),
                ("categories", !e.categories.is_empty()),
                ("totals", !e.totals.is_empty()),
                ("bins", e.bins.is_some()),
                ("bin_width", e.bin_width.is_some()),
                ("stacking", e.stacking != Default::default()),
                (
                    "legend",
                    !matches!(e.legend, LegendPos::Auto | LegendPos::None),
                ),
                ("labels/percent", label.is_some_and(|l| l.percent)),
                (
                    "labels/position",
                    label.is_some_and(|l| l.position != LabelPos::Auto),
                ),
                ("x_axis", e.x_axis != Default::default()),
                ("y_axis", e.y_axis != Default::default()),
                ("y2_axis", e.y2_axis != Default::default()),
                ("smooth", e.smooth),
                ("markers", e.markers.is_some()),
                ("gap", e.gap.is_some()),
                ("hole", e.hole.is_some()),
                ("filled", e.filled),
                ("shadow", e.finish.shadow.is_some()),
                ("glow", e.finish.glow.is_some()),
                ("soft_edge", e.finish.soft_edge.is_some()),
                ("3d", e.finish.three_d.is_some()),
            ],
        );
        let mut parts = Vec::new();
        let Some(total) = self.gather(&e.tree, None, &format!("{path}/tree"), &mut parts) else {
            return;
        };
        self.chart_points = self.chart_points.saturating_add(parts.len());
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
        let names = !e.labels.1;
        let values = names && label.is_some_and(|l| l.value);
        let format = label.and_then(|l| l.format.as_ref()).or(e.format.as_ref());
        if let Some(f) = format
            && !is_number_format(f)
        {
            self.error(
                &format!("{path}/format"),
                format!("\"{f}\" is not a number format"),
                Some("for example \"#,##0\", \"0.0\" or \"0%\""),
            );
            return;
        }
        if values && format.is_some_and(|f| f.contains('.')) {
            self.warn(
                &format!("{path}/format"),
                format!("PowerPoint shows the numbers of a {word} as they are: it reads the point of a format differently on every computer"),
                Some("give values that are rounded, and leave the places out of the format"),
            );
        }
        let given: Vec<f64> = parts.iter().filter_map(|p| p.value).collect();
        let format = format.cloned().unwrap_or_else(|| usual_format(&given));
        let common = self.color_parts(e, &mut parts, ink, kept, path);

        let style = self.design.chart_style(ink);
        let title = e
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| {
                t.chars()
                    .take(self.limits.max_chart_label_chars)
                    .collect::<String>()
            });
        let points = |look: &RunProps| f64::from(look.size.unwrap_or(1200)) / 100.0;
        let title_size = points(&style.title);
        let above = title.as_ref().map_or(0.0, |_| title_size * 2.0);
        let room = Rect::new(
            frame.x,
            frame.y + above,
            frame.w,
            (frame.h - above).max(1.0),
        );
        let levels = parts.iter().map(|p| p.level + 1).max().unwrap_or(1);
        // Where everything goes.
        let ring = room.w.min(room.h) / 2.0 / (levels + 1) as f64;
        let middle = (room.x + room.w / 2.0, room.y + room.h / 2.0);
        let mut angles: Vec<(f64, f64)> = vec![(0.0, 0.0); parts.len()];
        let base = points(&style.text);
        let least = crate::check::MIN_READABLE_PT.min(base);
        let banner = if levels > 1 && !sunburst {
            base * 1.9
        } else {
            0.0
        };
        let children = |of: Option<usize>, parts: &[Part]| -> Vec<usize> {
            (0..parts.len())
                .filter(|i| parts[*i].parent == of)
                .collect()
        };
        let mut open = vec![None];
        while let Some(of) = open.pop() {
            let inner = children(of, &parts);
            if inner.is_empty() {
                continue;
            }
            if sunburst {
                let mut at = of.map_or(0.0, |o| angles[o].0);
                for i in &inner {
                    let swing = parts[*i].sum / total * 2.0 * PI;
                    angles[*i] = (at, at + swing);
                    at += swing;
                }
            } else {
                let mut space = of.map_or(room, |o| parts[o].place);
                if of.is_some_and(|o| parts[o].level == 0) {
                    let head = banner.min(space.h * 0.5);
                    space = Rect::new(space.x, space.y + head, space.w, space.h - head);
                }
                let sizes: Vec<f64> = inner.iter().map(|i| parts[*i].sum).collect();
                for (i, place) in inner.iter().zip(squares(&sizes, space)) {
                    parts[*i].place = place;
                }
            }
            open.extend(inner.into_iter().map(Some));
        }

        // The labels: as large as usual if all that can be shown fit, or
        // else a little smaller.
        let lang = self.lang.clone().unwrap_or_default();
        let told = |p: &Part| {
            p.value
                .filter(|_| values)
                .map(|v| kheru_view::number_text(v, &format, &lang))
        };
        let family = self
            .design
            .fonts()
            .family(&crate::text::FontRef::Body)
            .to_owned();
        let holds = |i: usize, parts: &[Part], size: f64| -> bool {
            let p = &parts[i];
            let measure = |t: &str| -> f64 {
                t.chars()
                    .map(|c| crate::text::char_width(&family, true, c) * size)
                    .sum()
            };
            let (wide, high) = if sunburst {
                let (a, b) = angles[i];
                let near = ring * (p.level + 1) as f64 + EDGE;
                let across = 2.0 * near * ((b - a).min(PI) / 2.0).sin();
                (ring - 2.0 * EDGE, across - 1.0)
            } else if p.value.is_some() {
                (p.place.w - 2.0 * EDGE, p.place.h - 1.5 * EDGE)
            } else {
                // A heading stays on one line; what lies between it and
                // the rectangles has none.
                return p.level == 0 && measure(&p.name) <= p.place.w - 2.0 * EDGE;
            };
            let Some(mut count) = lines(&p.name, wide, &measure) else {
                return false;
            };
            if let Some(v) = told(p) {
                if measure(&v) > wide {
                    return false;
                }
                count += 1;
            }
            count as f64 * size * 1.2 <= high
        };
        let mut size = base;
        if names {
            let fit: Vec<usize> = (0..parts.len())
                .filter(|i| holds(*i, &parts, least))
                .collect();
            while size > least && !fit.iter().all(|i| holds(*i, &parts, size)) {
                size = (size - 0.5).max(least);
            }
            let silent: Vec<String> = (0..parts.len())
                .filter(|i| sunburst || parts[*i].level == 0 || parts[*i].value.is_some())
                .filter(|i| !fit.contains(i))
                .map(|i| format!("\"{}\"", parts[i].name.chars().take(40).collect::<String>()))
                .collect();
            for i in fit {
                parts[i].labelled = true;
            }
            if !silent.is_empty() {
                let more = match silent.len().saturating_sub(TOLD) {
                    0 => String::new(),
                    n => format!(" and {n} more"),
                };
                self.warn(
                    path,
                    format!(
                        "there is no room for the names of {}{more}",
                        silent[..silent.len().min(TOLD)].join(", ")
                    ),
                    Some("shorten the names, make the chart larger, put small parts together, or show fewer levels"),
                );
            }
        }

        // The drawing.
        let separator = Line::solid(
            self.background_color(),
            Emu::from_pt((1.5 * self.design.tokens.scale).max(0.75)),
        );
        let mut drawn: Vec<Shape> = Vec::new();
        let shape = |name: &str, frame: Rect, text: TextShape| {
            let mut s = Shape::new(name, frame, ShapeKind::Text(Box::new(text)));
            s.path = path.to_owned();
            s
        };
        if let Some(title) = &title {
            let para = self.line(
                &Inline::plain(title),
                title_size,
                true,
                ink,
                Align::Center,
                path,
            );
            let strip = Rect::new(frame.x, frame.y, frame.w, above);
            drawn.push(shape("Title", strip, words(vec![para], VAlign::Middle)));
        }
        for (i, p) in parts.iter().enumerate() {
            let heading = !sunburst && p.value.is_none();
            if heading && p.level > 0 {
                continue;
            }
            let (place, geometry) = if sunburst {
                let near = ring * (p.level + 1) as f64;
                wedge(middle, near, near + ring, angles[i].0, angles[i].1)
            } else if heading {
                let head = banner.min(p.place.h * 0.5);
                let strip = Rect::new(p.place.x, p.place.y, p.place.w, head);
                (strip, Geometry::rect())
            } else {
                (p.place, Geometry::rect())
            };
            let mut paras = Vec::new();
            if p.labelled {
                let align = if sunburst { Align::Center } else { Align::Left };
                for text in std::iter::once(p.name.clone()).chain(told(p)) {
                    paras.push(self.line(&Inline::plain(&text), size, true, p.ink, align, path));
                }
            }
            let mut body = TextShape {
                geometry,
                fill: Some(Fill::Solid(p.color)),
                line: Some(separator.clone()),
                ..words(Vec::new(), VAlign::Middle)
            };
            if !sunburst {
                body.text.paras = std::mem::take(&mut paras);
                body.text.insets = [EDGE, EDGE / 2.0, EDGE, EDGE / 2.0];
                body.text.anchor = if heading { VAlign::Middle } else { VAlign::Top };
            }
            drawn.push(shape(&p.name, place, body));
            if !paras.is_empty() {
                // Along the ray, never upside down.
                let mid = (angles[i].0 + angles[i].1) / 2.0;
                let r = ring * (p.level as f64 + 1.5);
                let (x, y) = (middle.0 + r * mid.sin(), middle.1 - r * mid.cos());
                let wide = ring - 2.0 * EDGE + 1.0;
                let high = size * 1.2 * 4.0;
                let at = Rect::new(x - wide / 2.0, y - high / 2.0, wide, high);
                let mut s = shape(&p.name, at, words(paras, VAlign::Middle));
                let turn = mid.to_degrees() + if mid < PI { -90.0 } else { 90.0 };
                s.rotate = turn.rem_euclid(360.0);
                drawn.push(s);
            }
        }
        let part = self.group();
        crate::draw::set_part(&mut drawn, part);

        let look = |color: Color| RunProps {
            size: Some((size * 100.0).round() as i32),
            bold: Some(true),
            fill: Some(Fill::Solid(color)),
            ..style.text.clone()
        };
        let told: Vec<String> = parts
            .iter()
            .filter(|p| p.level == 0)
            .take(8)
            .map(|p| {
                let sum = kheru_view::number_text(p.sum, &format, &lang);
                format!("{} {sum}", p.name)
            })
            .collect();
        let chart = TreeChart {
            kind: if sunburst {
                TreeKind::Sunburst
            } else {
                TreeKind::Treemap
            },
            title: title.clone(),
            title_look: style.title.clone(),
            value_name: "Value".to_owned(),
            nodes: parts
                .iter()
                .map(|p| Node {
                    level: p.level,
                    name: p.name.clone(),
                    value: p.value,
                    color: p.color,
                    label: p.labelled,
                    look: (p.ink != common).then(|| look(p.ink)),
                })
                .collect(),
            names,
            values,
            number_format: Some(format.clone()),
            text: look(common),
            separator,
        };
        if let Err(problem) = chart.check() {
            self.error(path, format!("the chart cannot be drawn: {problem}"), None);
            return;
        }
        let own = self
            .described(e.alt.as_deref(), path)
            .filter(|a| !a.is_empty());
        let alt = own.unwrap_or_else(|| {
            let title = title.map_or(String::new(), |t| format!(" {t};"));
            format!("{word} chart:{title} {}", told.join(", "))
        });
        let mut group = Shape::new("Chart", frame, ShapeKind::Group(drawn));
        group.path = path.to_owned();
        group.alt = Some(alt.chars().take(crate::layout::MAX_ALT).collect());
        group.chart = Some(Box::new(chart));
        if let Some(n) = e
            .place
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            group.name = n.chars().take(120).collect();
            group.named = true;
        }
        out.push(group);
    }

    /// The colour of the lines that part areas: what is behind the chart.
    fn background_color(&self) -> Color {
        match self.ground {
            Some([r, g, b]) => Color::rgb(r, g, b),
            None => Color::scheme(SchemeColor::Bg1),
        }
    }
}

/// A text box for a label.
fn words(paras: Vec<crate::text::Para>, anchor: VAlign) -> TextShape {
    TextShape {
        text: Text {
            paras,
            insets: [0.0; 4],
            anchor,
            fit: Fit::Report,
            ..Text::empty()
        },
        ph: None,
        inherit_frame: false,
        geometry: Geometry::rect(),
        fill: None,
        line: Some(Line::none()),
        effects: None,
    }
}
