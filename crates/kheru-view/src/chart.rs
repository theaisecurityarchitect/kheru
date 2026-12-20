//! Charts, drawn from the values the file holds beside them.

mod dates;
mod look;
mod space;
mod trend;

use std::collections::HashMap;

use kheru_ooxml::{Element, ns};
use zeno::{Cap, Join};

use crate::canvas::{Matrix, Outline, Pen, Rgba, Step};
use crate::number::{Signs, show};
use crate::slide::Page;
use crate::style::{Fill, Line, fill_of, number};
use crate::text::{self, Span};

/// The signs of the points of lines that say nothing about them, by turns.
const SYMBOLS: [&str; 9] = [
    "diamond", "square", "triangle", "x", "star", "circle", "plus", "dot", "dash",
];

/// The most series and points that are drawn.
const MAX_SERIES: usize = 256;
const MAX_POINTS: usize = MAX_ALL;
/// The most points of all series together, names and sizes counted as well.
const MAX_ALL: usize = 200_000;
/// The most labels of points, and the most characters of one.
const MAX_LABELS: usize = 2000;
const MAX_LABEL: usize = 300;
/// The most lines of a grid.
const MAX_TICKS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Bar,
    Line,
    Area,
    Pie,
    Scatter,
    Bubble,
    Radar,
    Surface,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stack {
    No,
    Sum,
    Percent,
}

struct Series<'e> {
    el: &'e Element,
    name: String,
    index: usize,
    /// The names of the points, with those of all levels if there are more.
    labels: Vec<String>,
    /// The levels of names, the innermost first: where each name begins.
    levels: Vec<Vec<(usize, String)>>,
    /// The format of names that are numbers.
    label_code: String,
    xs: Vec<Option<f64>>,
    values: Vec<Option<f64>>,
    sizes: Vec<Option<f64>>,
    code: String,
    /// What single points say about themselves, by their place.
    own: HashMap<usize, &'e Element>,
    /// What is said about labels: for all points, and for single ones.
    labelled: Option<&'e Element>,
    marks: HashMap<usize, &'e Element>,
    bars: Vec<ErrorBars<'e>>,
    trends: Vec<Trend<'e>>,
}

/// A trend line of a series: its curve over the numbers across, or the
/// points it leads through.
struct Trend<'e> {
    el: &'e Element,
    /// From where to where it reaches, and its heights.
    points: Vec<(f64, f64)>,
    /// The equation and how well it fits, if that is wanted.
    says: Vec<Vec<trend::Piece>>,
}

/// Lines that reach from the points of a series.
struct ErrorBars<'e> {
    el: &'e Element,
    /// Along the numbers across, not along the values.
    across: bool,
    /// How far down and up from each point.
    reach: Vec<(f64, f64)>,
}

struct Group<'e> {
    el: &'e Element,
    kind: Kind,
    stack: Stack,
    /// Bars that lie.
    flat: bool,
    series: Vec<Series<'e>>,
    axes: Vec<String>,
}

#[derive(Clone)]
struct Axis<'e> {
    el: &'e Element,
    id: String,
    values: bool,
    low: f64,
    high: f64,
    step: f64,
    log: Option<f64>,
    reversed: bool,
    shown: bool,
    /// What the values are divided by where they are shown.
    unit: f64,
}

/// A rectangle: x, y, width and height.
type Area = (f64, f64, f64, f64);

fn c<'e>(el: &'e Element, name: &str) -> Option<&'e Element> {
    el.child(ns::C, name)
}

fn val<'e>(el: &'e Element, name: &str) -> Option<&'e str> {
    c(el, name)?.attr("val")
}

fn on(el: &Element, name: &str) -> Option<bool> {
    let e = c(el, name)?;
    Some(e.attr("val").is_none_or(|v| v == "1" || v == "true"))
}

fn num(el: &Element, name: &str) -> Option<f64> {
    number(c(el, name)?, "val")
}

/// A text of a chart, cut to what one label may have.
fn short(text: &str) -> String {
    text.chars().take(MAX_LABEL).collect()
}

/// Elements with an index, by that; the first one counts.
fn by_index<'e>(el: Option<&'e Element>, name: &'static str) -> HashMap<usize, &'e Element> {
    let mut out = HashMap::new();
    for e in el.into_iter().flat_map(|e| e.children_named(ns::C, name)) {
        if let Some(i) = num(e, "idx").filter(|i| (0.0..MAX_POINTS as f64).contains(i)) {
            out.entry(i as usize).or_insert(e);
        }
    }
    out
}

/// The points of a cache, by their place, and the format of the numbers.
/// `room` says how many there may still be.
fn points(el: Option<&Element>, room: &mut usize) -> (Vec<Option<String>>, Option<String>) {
    let most = MAX_POINTS.min(*room);
    let mut out: Vec<Option<String>> = Vec::new();
    let mut code = None;
    let Some(el) = el else { return (out, code) };
    let cache = el.elements().find_map(|e| match e.local() {
        "strRef" => c(e, "strCache"),
        "numRef" => c(e, "numCache"),
        "multiLvlStrRef" => c(e, "multiLvlStrCache").and_then(|m| c(m, "lvl")),
        "strLit" | "numLit" => Some(e),
        _ => None,
    });
    let Some(cache) = cache else {
        return (out, code);
    };
    code = c(cache, "formatCode").map(Element::text);
    let count = num(cache, "ptCount").unwrap_or(0.0).clamp(0.0, most as f64) as usize;
    out.resize(count, None);
    for p in cache.children_named(ns::C, "pt") {
        let Some(i) = number(p, "idx").filter(|i| *i >= 0.0) else {
            continue;
        };
        if i >= most as f64 {
            // Then it is said that some are missing.
            *room = 0;
            return (out, code);
        }
        let i = i as usize;
        if out.len() <= i {
            out.resize(i + 1, None);
        }
        out[i] = c(p, "v").map(|v| short(&v.text()));
    }
    *room -= out.len();
    (out, code)
}

/// How far the levels of names are from each other beside and below a chart,
/// in sizes of their letters. Measured in PowerPoint.
const PITCH: (f64, f64) = (2.0, 1.8);

/// The most levels of names below an axis.
const MAX_LEVELS: usize = 8;

/// The levels of names that stand in groups, the innermost first; nothing if
/// there is only one.
fn levels(el: Option<&Element>, room: &mut usize) -> Vec<Vec<(usize, String)>> {
    let cache = el
        .and_then(|e| c(e, "multiLvlStrRef"))
        .and_then(|r| c(r, "multiLvlStrCache"));
    let Some(cache) = cache else {
        return Vec::new();
    };
    let mut out: Vec<Vec<(usize, String)>> = Vec::new();
    for level in cache.children_named(ns::C, "lvl").take(MAX_LEVELS) {
        let mut names: Vec<(usize, String)> = level
            .children_named(ns::C, "pt")
            .take(MAX_POINTS.min(*room))
            .filter_map(|p| {
                let i = number(p, "idx").filter(|i| (0.0..MAX_POINTS as f64).contains(i))?;
                Some((i as usize, short(&c(p, "v")?.text())))
            })
            .collect();
        *room -= names.len();
        names.sort_by_key(|n| n.0);
        out.push(names);
    }
    if out.len() < 2 { Vec::new() } else { out }
}

fn numbers(list: &[Option<String>]) -> Vec<Option<f64>> {
    list.iter()
        .map(|v| {
            v.as_deref()?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && v.abs() < 1.0e100)
        })
        .collect()
}

fn read_series<'e>(
    el: &'e Element,
    group: &'e Element,
    signs: Signs,
    // Whether the axis is one of time, and what its numbers lack to the
    // usual count of days; and whether the other one is one of powers.
    (dated, shift, powers): (bool, f64, bool),
    room: &mut usize,
) -> Series<'e> {
    let cats = c(el, "cat").or_else(|| c(el, "xVal"));
    let (values, code) = points(c(el, "val").or_else(|| c(el, "yVal")), room);
    let (mut labels, label_code) = points(cats, room);
    let levels = levels(cats, room);
    if !levels.is_empty() {
        // Where only one line is shown, all names stand in it.
        for (i, label) in labels.iter_mut().enumerate() {
            let all: Vec<&str> = levels
                .iter()
                .rev()
                .filter_map(|l| {
                    let next = l.partition_point(|n| n.0 <= i);
                    Some(l.get(next.checked_sub(1)?)?.1.as_str())
                })
                .collect();
            *label = Some(short(&all.join(" ")));
        }
    }
    let labelled = c(el, "dLbls").or_else(|| c(group, "dLbls"));
    let name = c(el, "tx").map(|t| match c(t, "v") {
        Some(v) => short(&v.text()),
        None => points(Some(t), room)
            .0
            .into_iter()
            .flatten()
            .next()
            .unwrap_or_default(),
    });
    let mut xs = numbers(&labels);
    if dated {
        for x in xs.iter_mut().flatten() {
            *x += shift;
        }
    }
    let values = numbers(&values);
    // One across and one along is all there is.
    let bars = el.children_named(ns::C, "errBars").take(2);
    let points_ = matches!(group.local(), "scatterChart" | "bubbleChart");
    let bars = bars.map(|b| error_bars(b, &xs, &values, room)).collect();
    let trends = el
        .children_named(ns::C, "trendline")
        .take(4)
        .map(|t| {
            trend_of(
                t,
                (points_ || dated).then_some(&xs),
                &values,
                (signs, dated, powers),
            )
        })
        .collect();
    let order = num(el, "idx").unwrap_or(0.0).clamp(0.0, 1.0e6) as usize;
    Series {
        el,
        name: name.unwrap_or_else(|| format!("Series{}", order + 1)),
        index: order,
        // Numbers as labels are shown in their format.
        labels: labels
            .iter()
            .zip(&xs)
            .map(|(l, x)| match (x, &label_code) {
                (Some(x), Some(code)) => show(*x, code, signs),
                _ => l.clone().unwrap_or_default(),
            })
            .collect(),
        levels,
        label_code: label_code.unwrap_or_default(),
        xs,
        values,
        sizes: numbers(&points(c(el, "bubbleSize"), room).0),
        code: code.unwrap_or_default(),
        own: by_index(Some(el), "dPt"),
        marks: by_index(labelled, "dLbl"),
        labelled,
        bars,
        trends,
    }
}

/// Works out a trend line. Without numbers across the points are counted.
fn trend_of<'e>(
    el: &'e Element,
    xs: Option<&Vec<Option<f64>>>,
    values: &[Option<f64>],
    (signs, sorted, powers): (Signs, bool, bool),
) -> Trend<'e> {
    let x_of = |i: usize| {
        xs.and_then(|x| x.get(i).copied().flatten())
            .unwrap_or(i as f64 + 1.0)
    };
    let mut p: Vec<(f64, f64)> = values
        .iter()
        .enumerate()
        .filter_map(|(i, v)| Some((x_of(i), (*v)?)))
        .collect();
    if sorted {
        p.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut out = Trend {
        el,
        points: Vec::new(),
        says: Vec::new(),
    };
    let kind = val(el, "trendlineType").unwrap_or("linear");
    if kind == "movingAvg" {
        let n = num(el, "period").unwrap_or(2.0).clamp(2.0, 255.0) as usize;
        out.points = p
            .windows(n)
            .filter_map(|w| Some((w.last()?.0, w.iter().map(|p| p.1).sum::<f64>() / n as f64)))
            .collect();
        return out;
    }
    let order = num(el, "order").unwrap_or(2.0).clamp(1.0, 6.0) as usize;
    let Some(curve) = trend::Curve::fit(kind, order, num(el, "intercept"), &p) else {
        return out;
    };
    let (low, high) = p
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let further = |n: &str| num(el, n).unwrap_or(0.0).clamp(0.0, 1.0e6);
    let (low, high) = (low - further("backward"), high + further("forward"));
    // On an axis of powers a straight line is bent.
    let steps = if kind == "linear" && !powers { 1 } else { 120 };
    out.points = (0..=steps)
        .map(|i| low + (high - low) * f64::from(i) / f64::from(steps))
        .filter_map(|x| Some((x, curve.at(x)?)))
        .collect();
    let code = c(el, "trendlineLbl")
        .and_then(|l| c(l, "numFmt"))
        .and_then(|f| f.attr("formatCode"));
    // What is not said is shown, as PowerPoint does it.
    if on(el, "dispEq") != Some(false) {
        out.says.push(curve.equation(code, signs));
    }
    if on(el, "dispRSqr") != Some(false) {
        let fits = trend::figure(curve.fits(&p), code, signs);
        out.says.push(vec![(format!("R² = {fits}"), false)]);
    }
    out
}

/// The error bars of a series.
fn error_bars<'e>(
    el: &'e Element,
    xs: &[Option<f64>],
    values: &[Option<f64>],
    room: &mut usize,
) -> ErrorBars<'e> {
    let fixed = num(el, "val").unwrap_or(0.0);
    let mut own = |name: &str| numbers(&points(c(el, name), room).0);
    let (plus, minus) = (own("plus"), own("minus"));
    let kind = val(el, "errValType").unwrap_or("fixedVal");
    let across = val(el, "errDir") == Some("x");
    let values = if across { xs } else { values };
    let which = val(el, "errBarType").unwrap_or("both");
    // What PowerPoint works out from all values: their middle and how far
    // they lie from it.
    let there = || values.iter().flatten();
    let n = there().count() as f64;
    let mean = there().sum::<f64>() / n.max(1.0);
    let spread = (there().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0)).sqrt();
    let long = |i: usize, v: f64, own: &[Option<f64>], down: bool| {
        let far = match kind {
            "cust" => own.get(i).copied().flatten().unwrap_or(0.0),
            "percentage" => v.abs() * fixed / 100.0,
            "stdErr" => spread / n.max(1.0).sqrt(),
            "stdDev" => spread * fixed,
            _ => fixed,
        };
        let far = if which == if down { "plus" } else { "minus" } {
            0.0
        } else {
            far
        };
        // Those of the standard deviation stand around the middle of all
        // values, not at their own.
        match (kind, down) {
            ("stdDev", true) => far + v - mean,
            ("stdDev", false) => far + mean - v,
            _ => far,
        }
    };
    *room = room.saturating_sub(values.len());
    let reach = values.iter().enumerate().map(|(i, v)| {
        let v = v.unwrap_or(0.0);
        (long(i, v, &minus, true), long(i, v, &plus, false))
    });
    ErrorBars {
        el,
        across,
        reach: reach.collect(),
    }
}

/// A step that gives round numbers: 1, 2 or 5 times a power of ten.
fn round_step(raw: f64) -> f64 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let power = 10.0_f64.powf(raw.log10().floor());
    let n = raw / power;
    let by = if n <= 1.0 + 1.0e-9 {
        1.0
    } else if n <= 2.0 + 1.0e-9 {
        2.0
    } else if n <= 5.0 + 1.0e-9 {
        5.0
    } else {
        10.0
    };
    by * power
}

impl Axis<'_> {
    /// Chooses what the axis does not say, for values from `low` to `high`
    /// and room for so many steps.
    fn settle(&mut self, low: f64, high: f64, steps: f64, air: f64) {
        let scaling = c(self.el, "scaling");
        let own = |n: &str| scaling.and_then(|s| num(s, n));
        let (mut lo, mut hi) = (low, high);
        if !(lo.is_finite() && hi.is_finite()) {
            (lo, hi) = (0.0, 1.0);
        }
        if let Some(base) = own("logBase").filter(|b| (2.0..=1000.0).contains(b)) {
            self.log = Some(base);
            let floor = |v: f64| base.powf(v.max(1.0e-30).log(base).floor());
            let ceil = |v: f64| base.powf(v.max(1.0e-30).log(base).ceil());
            self.low = own("min").filter(|v| *v > 0.0).unwrap_or_else(|| floor(lo));
            self.high = own("max")
                .filter(|v| *v > self.low)
                .unwrap_or_else(|| ceil(hi));
            if self.high <= self.low {
                self.high = self.low * base;
            }
            self.step = base;
            return;
        }
        // The axis starts at zero, unless the values lie close together.
        if lo > 0.0 && (hi - lo) > hi * 0.1667 || lo == hi && lo > 0.0 {
            lo = 0.0;
        } else if hi < 0.0 && (hi - lo) > -lo * 0.1667 || lo == hi && hi < 0.0 {
            hi = 0.0;
        }
        if lo == hi {
            hi = lo + 1.0;
        }
        let span = hi - lo;
        let (min, max) = (own("min"), own("max"));
        // Some air above the highest value and below the lowest.
        let top = max.unwrap_or(if hi > 0.0 { hi + span * air } else { hi });
        let bottom = min.unwrap_or(
            if lo == 0.0 || lo > 0.0 && lo - span * 0.5 < 0.0 && lo < span {
                if lo > 0.0 { 0.0 } else { lo }
            } else {
                lo - span * air
            },
        );
        let step = num(self.el, "majorUnit")
            .filter(|s| *s > 0.0)
            .unwrap_or_else(|| round_step((top - bottom) / steps.max(1.0)));
        let step = if (top - bottom) / step > MAX_TICKS as f64 {
            round_step((top - bottom) / 10.0)
        } else {
            step
        };
        self.low = min.unwrap_or_else(|| (bottom / step + 1.0e-9).floor() * step);
        self.high = max.unwrap_or_else(|| (top / step - 1.0e-9).ceil() * step);
        if self.high <= self.low {
            self.high = self.low + step;
        }
        self.step = step;
    }

    /// Where a value lies, from 0 at the beginning to 1 at the end.
    fn at(&self, v: f64) -> f64 {
        let t = match self.log {
            Some(b) => {
                let f = |v: f64| v.max(1.0e-300).log(b);
                (f(v) - f(self.low)) / (f(self.high) - f(self.low)).max(1.0e-12)
            }
            None => (v - self.low) / (self.high - self.low),
        };
        let t = t.clamp(-0.5, 1.5);
        if self.reversed { 1.0 - t } else { t }
    }

    fn ticks(&self) -> Vec<f64> {
        let mut out = Vec::new();
        if let Some(b) = self.log {
            let mut v = self.low;
            while v <= self.high * 1.000_001 && out.len() < MAX_TICKS {
                out.push(v);
                v *= b;
            }
            return out;
        }
        for i in 0..MAX_TICKS {
            let v = self.low + self.step * i as f64;
            if v > self.high + self.step * 1.0e-6 {
                break;
            }
            // So that nothing is a little beside zero.
            out.push(if v.abs() < self.step * 1.0e-9 { 0.0 } else { v });
        }
        out
    }

    /// Where the other axis crosses: at zero, if that is on the axis.
    fn zero(&self) -> f64 {
        if self.log.is_some() {
            return self.low;
        }
        0.0_f64.max(self.low).min(self.high)
    }
}

struct Drawing<'p, 'd, 'a, 'e> {
    page: &'p mut Page<'d, 'a>,
    m: Matrix,
    root: &'e Element,
    signs: Signs,
    /// The look of text nothing else says something about.
    text: Span,
    w: f64,
    h: f64,
    /// What the values of the series being drawn are divided by.
    unit: f64,
    /// The look the chart has by number, and how many series there are.
    number: look::Number,
    many: usize,
}

/// Draws the chart of a part into a frame of this size.
pub fn draw(page: &mut Page, root: &Element, m: &Matrix, w: f64, h: f64) {
    let Some(chart) = c(root, "chart") else {
        return page.missing(m, w, h, "a chart without content");
    };
    let Some(plot) = c(chart, "plotArea") else {
        return page.missing(m, w, h, "a chart without content");
    };
    let signs = Signs::of(val(root, "lang").unwrap_or("en"));
    let mut groups = Vec::new();
    let mut left = MAX_SERIES;
    let mut room = MAX_ALL;
    // Some files count their days from 1904 on.
    let shift = if on(root, "date1904") == Some(true) {
        1462.0
    } else {
        0.0
    };
    for el in plot.elements() {
        let name = el.local();
        if !name.ends_with("Chart") {
            continue;
        }
        let kind = match name {
            "barChart" | "bar3DChart" => Kind::Bar,
            "lineChart" | "line3DChart" => Kind::Line,
            "areaChart" | "area3DChart" => Kind::Area,
            "stockChart" => Kind::Line,
            "surfaceChart" | "surface3DChart" => Kind::Surface,
            "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => Kind::Pie,
            "scatterChart" => Kind::Scatter,
            "bubbleChart" => Kind::Bubble,
            "radarChart" => Kind::Radar,
            _ => return page.missing(m, w, h, "a chart of a rare kind"),
        };
        let mine = |a: &&Element| {
            let id = val(a, "axId");
            el.children_named(ns::C, "axId")
                .any(|i| i.attr("val") == id)
        };
        let dated = plot
            .elements()
            .any(|a| a.local() == "dateAx" && mine(&a) && !name.contains("3D"));
        let powers = plot
            .elements()
            .filter(mine)
            .any(|a| c(a, "scaling").is_some_and(|s| c(s, "logBase").is_some()));
        let series: Vec<Series> = el
            .children_named(ns::C, "ser")
            .take(left)
            .map(|s| read_series(s, el, signs, (dated, shift, powers), &mut room))
            .collect();
        left -= series.len();
        groups.push(Group {
            el,
            kind,
            stack: match val(el, "grouping") {
                Some("stacked") => Stack::Sum,
                Some("percentStacked") => Stack::Percent,
                _ => Stack::No,
            },
            flat: val(el, "barDir") == Some("bar"),
            series,
            axes: el
                .children_named(ns::C, "axId")
                .filter_map(|a| a.attr("val"))
                .map(str::to_owned)
                .collect(),
        });
    }
    if room == 0 || left == 0 {
        page.look
            .note("a chart has too many points; the last ones are missing");
    }
    let props: Vec<&Element> = c(root, "txPr").into_iter().collect();
    let text = page.chart_text(&props, 10.0);
    let mut d = Drawing {
        page,
        m: *m,
        root,
        signs,
        text,
        w,
        h,
        unit: 1.0,
        number: look::Number::of(root),
        many: groups.iter().map(|g| g.series.len()).sum(),
    };
    d.text = d.style(None, 10.0);
    if let Some((ground, line)) = d.number.ground(&d.page.look) {
        let props = c(root, "spPr");
        if props.and_then(fill_of).is_none() {
            d.rect((0.0, 0.0, w, h), &Fill::Solid(ground));
        }
        if props.and_then(|p| p.child(ns::A, "ln")).is_none()
            && let Some(line) = line
        {
            d.page.chart_line(&Outline::rect(0.0, 0.0, w, h), m, &line);
        }
    }
    d.frame(c(root, "spPr"), (0.0, 0.0, w, h));
    d.all(chart, plot, &groups);
}

impl<'e> Drawing<'_, '_, '_, 'e> {
    /// The text style of an element with `c:txPr`.
    fn style(&self, el: Option<&Element>, size: f64) -> Span {
        let own = el.and_then(|e| c(e, "txPr"));
        let props: Vec<&Element> = own.into_iter().chain(c(self.root, "txPr")).collect();
        let mut look = self.page.chart_text(&props, size);
        if self.number.dark() && !look::colored(&props) {
            let [r, g, b] = self.page.look.slot("lt1").unwrap_or([255; 3]);
            look.color = [r, g, b, 255];
        }
        look
    }

    fn rect(&mut self, (x, y, w, h): Area, fill: &Fill) {
        let m = self.m.then_inner(Matrix::shift(x, y));
        self.page
            .chart_fill(&Outline::rect(0.0, 0.0, w, h), &m, fill, w, h);
    }

    /// The box behind something.
    fn frame(&mut self, props: Option<&Element>, area: Area) {
        let Some(p) = props else { return };
        if let Some(f) = fill_of(p) {
            let fill = self.page.look.fill(f, None);
            self.rect(area, &fill);
        }
        if let Some(line) = p
            .child(ns::A, "ln")
            .and_then(|l| self.page.look.line(&[l], None))
        {
            let o = Outline::rect(area.0, area.1, area.2, area.3);
            self.page.chart_line(&o, &self.m, &line);
        }
    }

    /// Draws one line of text. `h` says which part of it lies at `x`: 0 for
    /// its beginning, 1 for its end. `y` is the middle of its height.
    fn say(&mut self, text: &str, x: f64, y: f64, h: f64, look: &Span) {
        if text.is_empty() {
            return;
        }
        let w = text::width(look, text);
        let at = (x - w * h, y + look.size * 0.35);
        let m = self.m;
        self.page.line_of_text(&m, look, text, at);
    }

    /// The text of a title, if one was written, and its look.
    fn title(&self, el: Option<&Element>, size: f64) -> Option<(String, Span)> {
        let el = el?;
        let rich = c(el, "tx").and_then(|t| c(t, "rich"));
        let Some(rich) = rich else {
            let name = c(el, "tx").map(|t| points(Some(t), &mut 10).0);
            let text = name?.into_iter().flatten().next()?;
            return Some((text, self.style(Some(el), size)));
        };
        let mut text = String::new();
        let mut own: Option<Element> = None;
        for p in rich.children_named(ns::A, "p") {
            if !text.is_empty() {
                text.push(' ');
            }
            for r in p.elements() {
                if let Some(t) = r.child(ns::A, "t") {
                    text.push_str(&t.text());
                    own = own.or_else(|| r.child(ns::A, "rPr").cloned());
                }
            }
        }
        // The first run decides about the whole title.
        let mut look = self.page.chart_text(&[rich], size);
        if let Some(own) = own {
            if let Some(sz) = number(&own, "sz") {
                look.size = (sz / 100.0).clamp(1.0, 400.0);
            }
            if let Some(b) = crate::style::yes(&own, "b") {
                look.bold = b;
            }
            if let Some(f) = fill_of(&own)
                && let Fill::Solid(c) = self.page.look.fill(f, None)
            {
                look.color = c;
            }
        }
        let text: String = text.chars().take(500).collect();
        (!text.trim().is_empty()).then_some((text, look))
    }

    /// The title of a chart or of an axis. One without words says what it is.
    fn heading(&self, el: Option<&Element>, axis: bool) -> Option<(String, Span)> {
        let el = el?;
        let root = c(self.root, "txPr");
        let props = |e: Option<&'_ Element>, n: &str| -> Option<f64> {
            let run = e?.child(ns::A, "p")?.child(ns::A, "pPr")?;
            number(run.child(ns::A, "defRPr")?, n)
        };
        let rich = c(el, "tx").and_then(|t| c(t, "rich"));
        let own = rich.or_else(|| c(el, "txPr"));
        // The title of a chart is a little larger than its other text.
        let usual = props(root, "sz").map_or(10.0, |s| s / 100.0 * if axis { 1.0 } else { 1.2 });
        let size = props(own, "sz").map_or(usual, |s| s / 100.0);
        let (text, mut look) = match self.title(Some(el), size) {
            Some(found) => found,
            None => {
                let text = match (axis, self.german()) {
                    (true, true) => "Achsentitel",
                    (true, false) => "Axis Title",
                    (false, true) => "Diagrammtitel",
                    (false, false) => "Chart Title",
                };
                (text.to_owned(), self.style(Some(el), size))
            }
        };
        let runs = rich.into_iter().flat_map(|r| r.children_named(ns::A, "p"));
        let mut runs = runs.flat_map(|p| p.children_named(ns::A, "r"));
        let run = runs.next().and_then(|r| r.child(ns::A, "rPr"));
        let said = |n: &str| run.is_some_and(|r| r.attr(n).is_some());
        let basis = own
            .and_then(|r| r.child(ns::A, "p")?.child(ns::A, "pPr"))
            .and_then(|p| p.child(ns::A, "defRPr"));
        if rich.is_some() && basis.is_none() {
            // Text that knows nothing of the chart has the size of any text.
            if !said("sz") {
                look.size = 18.0;
            }
            if run.and_then(fill_of).is_none() && !self.number.dark() {
                look.color = [0, 0, 0, 255];
            }
        } else {
            if run.is_none_or(|r| r.attr("sz").is_none()) {
                look.size = size.clamp(1.0, 400.0);
            }
            if !said("b") && basis.is_none_or(|b| b.attr("b").is_none()) {
                look.bold = true;
            }
        }
        Some((text, look))
    }

    /// The colour a series has when nothing is said.
    fn accent(&self, i: usize) -> Rgba {
        self.number.color(&self.page.look, i, self.many)
    }

    /// The properties of a point: its own, or those of its series.
    fn point_props<'s>(s: &'s Series, i: usize) -> Option<&'s Element> {
        s.own
            .get(&i)
            .and_then(|p| c(p, "spPr"))
            .or_else(|| c(s.el, "spPr"))
    }

    fn fill_for(&self, s: &Series, i: usize, vary: bool) -> Fill {
        match Self::point_props(s, i).and_then(fill_of) {
            Some(f) => self.page.look.fill(f, None),
            None => {
                let color = if vary {
                    self.number.color(&self.page.look, i, s.values.len())
                } else {
                    self.accent(s.index)
                };
                self.number.fill(&self.page.look, color)
            }
        }
    }

    fn line_for(&self, props: Option<&Element>, usual: Option<Rgba>, width: f64) -> Option<Line> {
        let ln = props.and_then(|p| p.child(ns::A, "ln"));
        if let Some(l) = ln
            && fill_of(l).is_some()
        {
            return self.page.look.line(&[l], None);
        }
        Some(Line {
            fill: Fill::Solid(usual?),
            pen: Pen {
                width: ln
                    .and_then(|l| crate::style::length(l, "w"))
                    .unwrap_or(width),
                dash: Vec::new(),
                cap: Cap::Round,
                join: Join::Round,
                ..Pen::default()
            },
            head: None,
            tail: None,
        })
    }

    /// The line of an axis, of the grid or of what leads from one thing to
    /// another: its own, or that of the look of the chart.
    fn thin(&self, props: Option<&Element>) -> Option<Line> {
        let ln = props.and_then(|p| p.child(ns::A, "ln"));
        if let Some(l) = ln
            && fill_of(l).is_some()
        {
            return self.page.look.line(&[l], None);
        }
        let mut line = self.number.thin(&self.page.look)?;
        if let Some(w) = ln.and_then(|l| crate::style::length(l, "w")) {
            line.pen.width = w;
        }
        Some(line)
    }

    /// The line around a bar or a slice.
    fn edge_for(&self, s: &Series, i: usize) -> Option<Line> {
        let props = Self::point_props(s, i);
        if props.and_then(|p| p.child(ns::A, "ln")).is_some() {
            return self.line_for(props, None, 0.75);
        }
        self.number.edge(&self.page.look)
    }

    /// How wide the line of a series is when nothing is said.
    fn wide(&self) -> f64 {
        let thin = self.number.thin(&self.page.look);
        thin.map_or(0.75, |l| l.pen.width) * self.number.times()
    }

    /// Keeps what is drawn of a series, if it has effects.
    fn begin(&mut self, s: &Series) {
        let style = self.number.effects();
        self.page.begin_marks(c(s.el, "spPr"), style);
    }

    fn end(&mut self, s: &Series) {
        let style = self.number.effects();
        self.page.end_marks(c(s.el, "spPr"), style, &self.m);
    }

    /// What stays free around everything.
    fn pad(&self) -> f64 {
        5.0_f64.min(self.w * 0.02).min(self.h * 0.02)
    }

    fn all(&mut self, chart: &Element, plot: &'e Element, groups: &[Group]) {
        let pad = self.pad();
        let mut area = (pad, pad, self.w - 2.0 * pad, self.h - 2.0 * pad);
        let el = c(chart, "title");
        // A chart of one series is named after it.
        let mut all = groups.iter().flat_map(|g| &g.series);
        let only = all.next().filter(|_| all.next().is_none());
        let only = only.filter(|_| on(chart, "autoTitleDeleted") == Some(false));
        let named = el.is_some_and(|t| c(t, "tx").is_some());
        let title = match only.filter(|_| !named) {
            Some(s) => {
                let empty = Element::new(ns::C, "title");
                let look = self.heading(Some(el.unwrap_or(&empty)), false);
                look.map(|(_, look)| (s.name.clone(), look))
            }
            None => self.heading(el, false),
        };
        if let Some((text, look)) = title {
            let wide = text::width(&look, &text);
            let mut at = (self.w / 2.0 - wide / 2.0, look.size * 0.6 + 8.2);
            // Where it was put by hand.
            let by = el
                .and_then(|t| c(t, "layout"))
                .and_then(|l| c(l, "manualLayout"));
            if let Some(l) = by {
                for (n, mode, at, all, more) in [
                    ("x", "xMode", &mut at.0, self.w, 0.0),
                    ("y", "yMode", &mut at.1, self.h, look.size * 0.6 + 3.6),
                ] {
                    if let Some(v) = num(l, n).map(|v| v.clamp(-1.0, 1.0)) {
                        *at = if val(l, mode) == Some("edge") {
                            v * all + more
                        } else {
                            *at + v * all
                        };
                    }
                }
            }
            self.say(&text, at.0, at.1, 0.0, &look);
            if !el.is_some_and(|t| on(t, "overlay") == Some(true)) {
                let used = look.size * 1.27 + 11.6 - pad;
                area.1 += used;
                area.3 -= used;
            }
        }
        if let Some(legend) = c(chart, "legend") {
            area = self.legend(legend, plot, groups, area);
        }
        if area.2 < 10.0 || area.3 < 10.0 {
            return;
        }
        let Some(first) = groups.first() else { return };
        let deep = first.el.local().contains("3D") || first.kind == Kind::Surface;
        match first.kind {
            Kind::Pie if deep => self.space_pie(chart, first, area),
            _ if deep => self.space(chart, plot, groups, area),
            Kind::Pie if first.el.local() == "ofPieChart" => self.pie_of_pie(first, area),
            Kind::Pie => {
                for g in groups {
                    self.pie(g, area);
                }
            }
            Kind::Radar => self.radar(plot, groups, area),
            _ => self.grid(plot, groups, area),
        }
    }

    /// Draws the legend and gives back what is left for the chart.
    fn legend(&mut self, el: &Element, plot: &Element, groups: &[Group], area: Area) -> Area {
        let look = self.style(Some(el), 10.0);
        let gone: Vec<usize> = el
            .children_named(ns::C, "legendEntry")
            .filter(|e| on(e, "delete") == Some(true))
            .filter_map(|e| num(e, "idx"))
            .map(|i| i.max(0.0) as usize)
            .collect();
        struct Entry {
            text: String,
            fill: Fill,
            line: Option<Line>,
            dot: bool,
            /// Whether the sign is round, as those of bubbles are.
            round: bool,
            mark: Option<Mark>,
        }
        let mut entries: Vec<Entry> = Vec::new();
        for g in groups {
            if g.kind == Kind::Surface {
                for (text, fill) in self.band_names(plot, g) {
                    entries.push(Entry {
                        text,
                        fill,
                        line: None,
                        dot: false,
                        round: false,
                        mark: None,
                    });
                }
                continue;
            }
            let vary = match g.kind {
                Kind::Pie => on(g.el, "varyColors") != Some(false),
                // A single series with a colour for each bar.
                Kind::Bar | Kind::Bubble => {
                    g.series.len() == 1 && on(g.el, "varyColors") == Some(true)
                }
                _ => false,
            };
            if vary {
                if let Some(s) = g.series.first() {
                    // Only the first entries find a place.
                    for i in 0..s.values.len().max(s.labels.len()).min(1000) {
                        entries.push(Entry {
                            text: s.labels.get(i).cloned().unwrap_or_default(),
                            fill: self.fill_for(s, i, true),
                            line: self.edge_for(s, i),
                            dot: false,
                            round: false,
                            mark: None,
                        });
                    }
                }
                continue;
            }
            for s in &g.series {
                let filled = val(g.el, "radarStyle") == Some("filled");
                let lined = matches!(g.kind, Kind::Line | Kind::Scatter | Kind::Radar) && !filled;
                let (fill, line) = if lined {
                    let usual = (g.kind != Kind::Scatter
                        || val(g.el, "scatterStyle") != Some("marker"))
                    .then(|| self.accent(s.index));
                    (
                        Fill::None,
                        self.line_for(c(s.el, "spPr"), usual, self.wide()),
                    )
                } else {
                    (
                        self.fill_for(s, usize::MAX, false),
                        self.edge_for(s, usize::MAX),
                    )
                };
                entries.push(Entry {
                    text: s.name.clone(),
                    fill,
                    line,
                    dot: lined,
                    round: g.kind == Kind::Bubble,
                    mark: self.marker(g, s, 0).filter(|_| lined),
                });
            }
        }
        // Trend lines come after all series.
        for s in groups.iter().flat_map(|g| &g.series) {
            for t in &s.trends {
                let own = Some(self.accent(s.index));
                entries.push(Entry {
                    text: self.trend_name(t, s),
                    fill: Fill::None,
                    line: self.line_for(c(t.el, "spPr"), own, self.wide() / 2.0),
                    dot: true,
                    round: false,
                    mark: None,
                });
            }
        }
        let mut i = 0;
        entries.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        entries.truncate(200);
        if entries.is_empty() {
            return area;
        }
        let size = look.size;
        let keys = |e: &Entry| if e.dot { 20.5 } else { size * 0.5 };
        let gap = size * 0.2;
        let tall = size * 1.1 + 6.0;
        let pad = self.pad();
        let (x, y, w, h) = area;
        let side = val(el, "legendPos").unwrap_or("r");
        // Beside the chart it takes less than a third of it; long names go
        // on in another line.
        let beside = !matches!(side, "t" | "b");
        let most = if beside { self.w * 0.3 } else { w };
        let texts: Vec<Vec<String>> = entries
            .iter()
            .map(|e| {
                let room = (most - keys(e) - gap).max(size);
                let mut lines = wrapped(&e.text, &look, room);
                lines.truncate(if beside { 4 } else { 1 });
                lines
            })
            .collect();
        let widths: Vec<f64> = entries
            .iter()
            .zip(&texts)
            .map(|(e, lines)| {
                let wide = lines.iter().map(|l| text::width(&look, l));
                keys(e) + gap + wide.fold(0.0, f64::max)
            })
            .collect();
        let over = on(el, "overlay") == Some(true);
        let mut places = Vec::new();
        let rest = if matches!(side, "t" | "b") {
            // Rows, each in the middle. They move together before there is
            // another one.
            let all: f64 = widths.iter().sum();
            let between = widths.len().saturating_sub(1).max(1) as f64;
            let apart = ((w - all) / between).min(size * 0.4 + 8.0);
            let apart = if apart < 4.0 { size * 0.4 + 8.0 } else { apart };
            let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
            let mut used = 0.0;
            for (i, wide) in widths.iter().enumerate() {
                if used + wide > w + 0.01
                    && let Some(last) = rows.last()
                    && !last.is_empty()
                {
                    rows.push(Vec::new());
                    used = 0.0;
                }
                used += wide + apart;
                if let Some(last) = rows.last_mut() {
                    last.push(i);
                }
            }
            let all = tall * rows.len() as f64;
            let foot = 2.2 + size * 0.13;
            let top = if side == "t" {
                y + foot
            } else {
                y + h - all - foot
            };
            for (r, row) in rows.iter().enumerate() {
                let wide: f64 =
                    row.iter().map(|i| widths[*i]).sum::<f64>() + apart * (row.len() as f64 - 1.0);
                let mut at = x + (w - wide) / 2.0;
                for i in row {
                    places.push((*i, at, top + tall * (r as f64 + 0.5)));
                    at += widths[*i] + apart;
                }
            }
            let used = all + foot + 5.3;
            if side == "t" {
                (x, y + used, w, h - used)
            } else {
                (x, y, w, h - used)
            }
        } else {
            let wide = widths.iter().copied().fold(0.0, f64::max).min(w * 0.45);
            // What finds no place is left out.
            let deep = |i: usize| tall + size * 1.12 * (texts[i].len().max(1) - 1) as f64;
            let mut all = 0.0;
            let mut count = 0;
            for i in 0..entries.len() {
                if count > 0 && all + deep(i) > h {
                    break;
                }
                all += deep(i);
                count += 1;
            }
            let top = if side == "tr" {
                y
            } else {
                y + (h - all).max(0.0) / 2.0
            };
            let inset = 10.5 - pad;
            let left = if side == "l" {
                x + inset
            } else {
                x + w - wide - inset
            };
            let mut at = top;
            for i in 0..count {
                places.push((i, left, at + tall / 2.0));
                at += deep(i);
            }
            let used = wide + inset + 5.3 + pad;
            if side == "l" {
                (x + used, y, w - used, h)
            } else {
                (x, y, w - used, h)
            }
        };
        for (i, x, y) in places {
            let e = &entries[i];
            let key = keys(e);
            if e.dot {
                if let Some(l) = &e.line {
                    let o = Outline(vec![Step::Move(x, y), Step::Line(x + key, y)]);
                    self.page.chart_line(&o, &self.m, l);
                }
                if let Some(mark) = &e.mark {
                    self.dot(mark, (x + key / 2.0, y));
                }
            } else {
                let fill = e.fill.clone();
                let m = self.m.then_inner(Matrix::shift(x, y - key / 2.0));
                let o = if e.round {
                    Outline::ellipse(0.0, 0.0, key, key)
                } else {
                    Outline::rect(0.0, 0.0, key, key)
                };
                self.page.chart_fill(&o, &m, &fill, key, key);
                if let Some(l) = &e.line {
                    self.page.chart_line(&o, &m, l);
                }
            }
            for (k, line) in texts[i].iter().enumerate() {
                let y = y + size * 1.12 * k as f64;
                self.say(line, x + key + gap, y, 0.0, &look);
            }
        }
        if over { area } else { rest }
    }

    /// The labels of a point: its text, or nothing.
    fn label(
        &self,
        g: &Group,
        s: &Series,
        i: usize,
        share_: Option<f64>,
    ) -> Option<(String, Span, Option<String>)> {
        let all = s.labelled;
        let own = s.marks.get(&i).copied();
        let from = own.or(all)?;
        if on(from, "delete") == Some(true) {
            return None;
        }
        let value = s.values.get(i).copied().flatten()?;
        let place = val(from, "dLblPos")
            .or_else(|| all.and_then(|a| val(a, "dLblPos")))
            .map(str::to_owned);
        let look = {
            let props: Vec<&Element> = [Some(from), all, Some(self.root)]
                .into_iter()
                .flatten()
                .filter_map(|e| c(e, "txPr"))
                .collect();
            self.page.chart_text(&props, 10.0)
        };
        if own.is_some()
            && let Some((text, look)) = self.title(own, look.size)
        {
            return Some((text, look, place));
        }
        let shows = |n: &str| on(from, n) == Some(true);
        let code = c(from, "numFmt")
            .or_else(|| all.and_then(|a| c(a, "numFmt")))
            .filter(|f| crate::style::yes(f, "sourceLinked") != Some(true))
            .and_then(|f| f.attr("formatCode"));
        let mut parts = Vec::new();
        if shows("showSerName") {
            parts.push(s.name.clone());
        }
        if shows("showCatName") {
            parts.push(s.labels.get(i).cloned().unwrap_or_default());
        }
        if shows("showVal") {
            parts.push(show(value / self.unit, code.unwrap_or(&s.code), self.signs));
        }
        if shows("showPercent")
            && let Some(p) = share_
        {
            let code = code.filter(|c| c.contains('%')).unwrap_or("0%");
            parts.push(show(p, code, self.signs));
        }
        if parts.is_empty() {
            return None;
        }
        let between = c(from, "separator").map_or_else(
            || if g.kind == Kind::Pie { "\n" } else { ", " }.to_owned(),
            |s| s.text().chars().take(20).collect(),
        );
        Some((short(&parts.join(&between)), look, place))
    }

    /// Draws a label of one or more lines around its middle.
    fn say_lines(&mut self, text: &str, x: f64, y: f64, h: f64, look: &Span) {
        let lines: Vec<&str> = text.split('\n').take(10).collect();
        let tall = look.size * 1.2;
        let top = y - tall * (lines.len() as f64 - 1.0) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            self.say(line, x, top + tall * i as f64, h, look);
        }
    }

    fn pie(&mut self, g: &Group, area: Area) {
        let ring = g.el.local() == "doughnutChart";
        let vary = on(g.el, "varyColors") != Some(false);
        let hole = if ring {
            num(g.el, "holeSize").unwrap_or(50.0).clamp(1.0, 90.0) / 100.0
        } else {
            0.0
        };
        let start = num(g.el, "firstSliceAng").unwrap_or(0.0) - 90.0;
        let (x, y, w, h) = area;
        let series: &[Series] = if ring {
            &g.series
        } else {
            g.series.get(..1).unwrap_or_default()
        };
        // Labels outside of a pie need room around it.
        let outside = series.iter().any(|s| {
            (0..s.values.len().min(50)).all(|i| {
                self.label(g, s, i, Some(0.0))
                    .is_some_and(|l| !ring && matches!(l.2.as_deref(), Some("outEnd" | "bestFit")))
            })
        });
        // Slices that are moved outwards need it as well.
        let away = |s: &Series, i: usize| {
            let own = s.own.get(&i).and_then(|p| num(p, "explosion"));
            own.or_else(|| num(s.el, "explosion"))
                .unwrap_or(0.0)
                .clamp(0.0, 400.0)
                / 100.0
        };
        let most = series
            .iter()
            .flat_map(|s| (0..s.values.len()).map(|i| away(s, i)))
            .fold(0.0, f64::max);
        let free = 10.7 - self.pad() + if outside { 16.0 } else { 0.0 };
        let free = free.min(w.min(h) * 0.15);
        let full = (w.min(h) / 2.0 - free) / (1.0 + most);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let count = series.len().max(1) as f64;
        let on_ring = |deg: f64, r: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            (cx + r * c, cy + r * s)
        };
        for (n, s) in series.iter().enumerate() {
            let total: f64 = s.values.iter().flatten().map(|v| v.abs()).sum();
            if total <= 0.0 {
                continue;
            }
            let thick = full * (1.0 - hole) / count;
            let inner = full * hole + thick * n as f64;
            let outer = if ring { inner + thick } else { full };
            let mut at = start;
            let mut labels = Vec::new();
            self.begin(s);
            for (i, v) in s.values.iter().enumerate() {
                let part = v.unwrap_or(0.0).abs() / total;
                let swing = part * 360.0;
                if swing <= 0.0 {
                    continue;
                }
                if self.page.canvas.late() {
                    return;
                }
                let out = away(s, i) * full;
                let keep = self.m;
                let (sin, cos) = (at + swing / 2.0).to_radians().sin_cos();
                let moved = (out * cos, out * sin);
                self.m = self.m.then_inner(Matrix::shift(moved.0, moved.1));
                let mut o = Outline::default();
                let a = on_ring(at, outer);
                o.0.push(Step::Move(a.0, a.1));
                o.arc_from(a, outer, outer, at, swing);
                if inner > 0.0 {
                    let b = on_ring(at + swing, inner);
                    o.0.push(if swing >= 360.0 {
                        Step::Move(b.0, b.1)
                    } else {
                        Step::Line(b.0, b.1)
                    });
                    o.arc_from(b, inner, inner, at + swing, -swing);
                } else if swing < 360.0 {
                    o.0.push(Step::Line(cx, cy));
                }
                o.0.push(Step::Close);
                let fill = self.fill_for(s, i, vary);
                self.page
                    .chart_fill(&o, &self.m, &fill, 2.0 * full, 2.0 * full);
                if let Some(l) = self.edge_for(s, i) {
                    self.page.chart_line(&o, &self.m, &l);
                }
                self.m = keep;
                if labels.len() < MAX_LABELS
                    && let Some((text, look, place)) = self.label(g, s, i, Some(part))
                {
                    let mid = at + swing / 2.0;
                    let (wide, tall) = text.split('\n').fold((0.0_f64, 0.0), |(w, h), l| {
                        (w.max(text::width(&look, l)), h + look.size * 1.2)
                    });
                    let beyond = !ring
                        && match place.as_deref() {
                            Some("outEnd") => true,
                            Some("bestFit") => !crate::slice_holds(full, mid, swing, wide, tall),
                            _ => false,
                        };
                    let r = if beyond {
                        full + look.size * 0.52 + tall / 2.0 * mid.to_radians().sin().abs()
                    } else if ring {
                        (inner + outer) / 2.0
                    } else if place.as_deref() == Some("ctr") {
                        full * 0.5
                    } else {
                        full * 0.75
                    };
                    // Inside, the whole label stays within the pie.
                    let fits = |r: f64| {
                        let p = on_ring(mid, r);
                        (((p.0 - cx).abs() + wide / 2.0).hypot((p.1 - cy).abs() + tall / 2.0))
                            <= full
                    };
                    let mut r = r;
                    while !beyond && !ring && r > full * 0.3 && !fits(r) {
                        r -= full * 0.02;
                    }
                    if !beyond && !ring && matches!(place.as_deref(), Some("bestFit" | "inEnd")) {
                        while r < full && fits(r + full * 0.02) {
                            r += full * 0.02;
                        }
                    }
                    let p = on_ring(mid, r);
                    let side = if !beyond {
                        0.5
                    } else {
                        0.5 - mid.to_radians().cos() * 0.5
                    };
                    let p = (p.0 + moved.0, p.1 + moved.1);
                    labels.push((text, p, side, look));
                }
                at += swing;
            }
            self.end(s);
            for (text, p, side, look) in labels {
                self.say_lines(&text, p.0, p.1, side, &look);
            }
        }
    }

    /// A pie whose last or smallest slices are shown larger beside it.
    fn pie_of_pie(&mut self, g: &Group, area: Area) {
        let Some(s) = g.series.first() else { return };
        let values: Vec<f64> = s
            .values
            .iter()
            .map(|v| v.unwrap_or(0.0).abs())
            .filter(|v| v.is_finite())
            .collect();
        let total: f64 = values.iter().sum();
        let n = values.len();
        if total <= 0.0 || !total.is_finite() {
            return;
        }
        let at = num(g.el, "splitPos");
        let apart: Vec<bool> = match val(g.el, "splitType") {
            Some("val") => values.iter().map(|v| *v < at.unwrap_or(0.0)).collect(),
            Some("percent") => values
                .iter()
                .map(|v| v / total * 100.0 < at.unwrap_or(0.0))
                .collect(),
            Some("cust") => {
                let mut list = vec![false; n];
                if let Some(c) = c(g.el, "custSplit") {
                    for p in c.children_named(ns::C, "secondPiePt") {
                        let i = p.attr("val").and_then(|v| v.parse::<usize>().ok());
                        if let Some(p) = i.and_then(|i| list.get_mut(i)) {
                            *p = true;
                        }
                    }
                }
                list
            }
            _ => {
                let last = at.map_or(n.div_ceil(3), |v| v.clamp(0.0, 1.0e6) as usize);
                (0..n).map(|i| i + last >= n).collect()
            }
        };
        let bar = val(g.el, "ofPieType") == Some("bar");
        let gap = num(g.el, "gapWidth").unwrap_or(100.0).clamp(0.0, 500.0) / 100.0;
        let gap = if bar { gap / 2.0 } else { gap };
        let small = num(g.el, "secondPieSize").unwrap_or(75.0).clamp(5.0, 200.0) / 100.0;
        let across = 2.0 + gap + if bar { small } else { 2.0 * small };
        let vary = on(g.el, "varyColors") != Some(false);
        let outside = (0..n.min(50)).any(|i| {
            let label = self.label(g, s, i, Some(0.0));
            label.is_some_and(|l| matches!(l.2.as_deref(), Some("outEnd" | "bestFit")))
        });
        let (x, y, w, h) = area;
        let pad = 8.3_f64.min(w * 0.05).min(h * 0.05) + if outside { h * 0.08 } else { 0.0 };
        let r1 = ((w - 2.0 * pad) / across).min((h - 2.0 * pad) / (2.0 * small.max(1.0)));
        if r1 <= 0.0 {
            return;
        }
        let r2 = r1 * small;
        let left = x + (w - r1 * across) / 2.0;
        let (c1, cy) = (left + r1, y + h / 2.0);
        let c2 = left + 2.0 * r1 + gap * r1 + if bar { r2 / 2.0 } else { r2 };
        let part: f64 = (0..n).filter(|i| apart[*i]).map(|i| values[i]).sum();
        let half = part / total * 180.0;
        let ring = |cx: f64, r: f64, deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            (cx + r * c, cy + r * s)
        };
        let slice = |cx: f64, r: f64, at: f64, swing: f64| {
            let mut o = Outline::default();
            let a = ring(cx, r, at);
            o.0.push(Step::Move(a.0, a.1));
            o.arc_from(a, r, r, at, swing);
            if swing < 360.0 {
                o.0.push(Step::Line(cx, cy));
            }
            o.0.push(Step::Close);
            o
        };
        let mut labels = Vec::new();
        if part > 0.0
            && let Some(line) = c(g.el, "serLines").and_then(|l| self.thin(c(l, "spPr")))
        {
            let mut o = Outline::default();
            let to = if bar { c2 - r2 / 2.0 } else { c2 };
            for sign in [-1.0, 1.0] {
                let a = ring(c1, r1, sign * half);
                o.0.extend([Step::Move(a.0, a.1), Step::Line(to, cy + sign * r2)]);
            }
            self.page.chart_line(&o, &self.m, &line);
        }
        self.begin(s);
        // The first pie goes on below the slice that stands for the others.
        let mut at = half;
        let mut inner = half;
        let mut low = cy - r2;
        for (i, value) in values.iter().enumerate() {
            let value = *value;
            if value <= 0.0 {
                continue;
            }
            if self.page.canvas.late() {
                return;
            }
            let fill = self.fill_for(s, i, vary);
            let line = self.edge_for(s, i);
            // Where the label goes: the middle, its way and the radius.
            let (cx, mid, r);
            if !apart[i] {
                let swing = value / total * 360.0;
                (cx, mid, r) = (c1, at + swing / 2.0, r1);
                let o = slice(c1, r1, at, swing);
                self.page.chart_fill(&o, &self.m, &fill, 2.0 * r1, 2.0 * r1);
                if let Some(l) = line {
                    self.page.chart_line(&o, &self.m, &l);
                }
                at += swing;
            } else if bar {
                let tall = value / part * 2.0 * r2;
                let area = (c2 - r2 / 2.0, low, r2, tall);
                self.rect(area, &fill);
                if let Some(l) = line {
                    let o = Outline::rect(area.0, area.1, area.2, area.3);
                    self.page.chart_line(&o, &self.m, &l);
                }
                if let Some((text, look, _)) = self.label(g, s, i, Some(value / total)) {
                    labels.push((text, (c2, low + tall / 2.0), 0.5, look));
                }
                low += tall;
                continue;
            } else {
                let swing = value / part * 360.0;
                (cx, mid, r) = (c2, inner + swing / 2.0, r2);
                let o = slice(c2, r2, inner, swing);
                self.page.chart_fill(&o, &self.m, &fill, 2.0 * r2, 2.0 * r2);
                if let Some(l) = line {
                    self.page.chart_line(&o, &self.m, &l);
                }
                inner += swing;
            }
            if labels.len() < MAX_LABELS
                && let Some((text, look, place)) = self.label(g, s, i, Some(value / total))
            {
                let beyond = place.as_deref() == Some("outEnd");
                let by = if beyond {
                    r + look.size * 0.8
                } else if place.as_deref() == Some("ctr") {
                    r * 0.5
                } else {
                    r * 0.7
                };
                let side = if beyond {
                    0.5 - mid.to_radians().cos() * 0.5
                } else {
                    0.5
                };
                labels.push((text, ring(cx, by, mid), side, look));
            }
        }
        if part > 0.0 {
            // It stands for all others, as one more slice.
            let own = s.own.get(&n).and_then(|p| c(p, "spPr")).and_then(fill_of);
            let fill = match own {
                Some(f) => self.page.look.fill(f, None),
                None if vary => {
                    let color = self.number.color(&self.page.look, n, n);
                    self.number.fill(&self.page.look, color)
                }
                None => self.fill_for(s, usize::MAX, false),
            };
            let o = slice(c1, r1, -half, 2.0 * half);
            self.page.chart_fill(&o, &self.m, &fill, 2.0 * r1, 2.0 * r1);
        }
        self.end(s);
        for (text, p, side, look) in labels {
            self.say_lines(&text, p.0, p.1, side, &look);
        }
    }

    fn radar(&mut self, plot: &'e Element, groups: &[Group], area: Area) {
        let Some(mut axis) = axes(plot).into_iter().find(|a| a.values) else {
            return;
        };
        let all = || groups.iter().flat_map(|g| &g.series);
        let values = || all().flat_map(|s| s.values.iter().flatten().copied());
        let (lo, hi) = (
            values().fold(f64::MAX, f64::min).min(0.0),
            values().fold(f64::MIN, f64::max),
        );
        axis.settle(lo, hi, 10.0, 0.0);
        let n = all().map(|s| s.values.len()).max().unwrap_or(0);
        if n < 3 {
            return;
        }
        let look = self.style(axes(plot).iter().find(|a| !a.values).map(|a| a.el), 10.0);
        let (x, y, w, h) = area;
        let r = (w.min(h) / 2.0 - look.size * 1.44 - 5.0 + self.pad()).max(5.0);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        // Reversed categories run against the clock.
        let way = if axes(plot).iter().any(|a| !a.values && a.reversed) {
            -1.0
        } else {
            1.0
        };
        let spot = |i: usize, t: f64| {
            let a = way * std::f64::consts::TAU * i as f64 / n as f64 - std::f64::consts::FRAC_PI_2;
            (cx + r * t * a.cos(), cy + r * t * a.sin())
        };
        let grid = c(axis.el, "majorGridlines").and_then(|g| self.thin(c(g, "spPr")));
        if let Some(line) = grid {
            for v in axis.ticks() {
                if self.page.canvas.late() {
                    return;
                }
                let ring: Vec<(f64, f64)> = (0..n).map(|i| spot(i, axis.at(v))).collect();
                self.page
                    .chart_line(&Outline::polygon(&ring), &self.m, &line);
            }
        }
        if let Some(s) = all().next() {
            for i in (0..n).step_by(n.div_ceil(200)) {
                let p = spot(i, 1.0 + look.size / r);
                let side = 0.5 - (p.0 - cx) / r * 0.5;
                let text = s.labels.get(i).cloned().unwrap_or_default();
                self.say(&text, p.0, p.1, side.clamp(0.0, 1.0), &look);
            }
        }
        for g in groups {
            let filled = val(g.el, "radarStyle") == Some("filled");
            for s in &g.series {
                let ring: Vec<(f64, f64)> = (0..n)
                    .map(|i| {
                        let v = s.values.get(i).copied().flatten().unwrap_or(axis.low);
                        spot(i, axis.at(v))
                    })
                    .collect();
                let o = Outline::polygon(&ring);
                self.begin(s);
                if filled {
                    let fill = self.fill_for(s, usize::MAX, false);
                    self.page.chart_fill(&o, &self.m, &fill, w, h);
                }
                let usual = (!filled).then(|| self.accent(s.index));
                if let Some(l) = self.line_for(c(s.el, "spPr"), usual, self.wide()) {
                    self.page.chart_line(&o, &self.m, &l);
                }
                self.end(s);
                for (i, p) in ring.iter().enumerate() {
                    if self.page.canvas.late() {
                        return;
                    }
                    // A point that is not there gets no sign.
                    let there = s.values.get(i).is_some_and(Option::is_some);
                    if !filled
                        && there
                        && let Some(mark) = self.marker(g, s, i)
                    {
                        self.dot(&mark, *p);
                    }
                }
            }
        }
        let look = self.style(Some(axis.el), 10.0);
        if axis.shown {
            for v in axis.ticks() {
                let p = spot(0, axis.at(v));
                let text = show(v / axis.unit, &self.axis_code(&axis, ""), self.signs);
                self.say(&text, p.0 - look.size * 0.85, p.1, 1.0, &look);
            }
        }
    }

    fn axis_code(&self, axis: &Axis, usual: &str) -> String {
        match c(axis.el, "numFmt") {
            Some(f)
                if crate::style::yes(f, "sourceLinked") != Some(true)
                    || f.attr("formatCode").is_some_and(|c| c != "General") =>
            {
                f.attr("formatCode").unwrap_or("General").to_owned()
            }
            _ => usual.to_owned(),
        }
    }

    /// Charts between two axes.
    fn grid(&mut self, plot: &'e Element, groups: &[Group], area: Area) {
        let mut all = axes(plot);
        let flat = groups.iter().any(|g| g.kind == Kind::Bar && g.flat);
        let points_ = |g: &Group| matches!(g.kind, Kind::Scatter | Kind::Bubble);

        // The axes of each group: along the bottom (or the left, for bars
        // that lie) and up the side.
        let pair = |g: &Group, all: &[Axis]| -> (Option<usize>, Option<usize>) {
            let mine: Vec<usize> = g
                .axes
                .iter()
                .filter_map(|id| all.iter().position(|a| a.id == *id))
                .collect();
            if points_(g) {
                let across = |i: &&usize| matches!(val(all[**i].el, "axPos"), Some("b" | "t"));
                let x = mine.iter().find(across).copied();
                let y = mine.iter().find(|i| Some(**i) != x).copied();
                return (x, y);
            }
            (
                mine.iter().find(|i| !all[**i].values).copied(),
                mine.iter().find(|i| all[**i].values).copied(),
            )
        };
        let look = self.text.clone();
        let mut ranges: Vec<Option<(f64, f64)>> = vec![None; all.len()];
        let logs: Vec<bool> = all
            .iter()
            .map(|a| c(a.el, "scaling").is_some_and(|s| c(s, "logBase").is_some()))
            .collect();
        let mut widen = |i: Option<usize>, v: f64| {
            // Nothing below zero has a place on an axis of powers.
            if v <= 0.0 && i.is_some_and(|i| logs[i]) {
                return;
            }
            if let Some(r) = i.and_then(|i| ranges.get_mut(i)) {
                let (a, b) = r.unwrap_or((v, v));
                *r = Some((a.min(v), b.max(v)));
            }
        };
        for g in groups {
            let (xi, yi) = pair(g, &all);
            if g.stack == Stack::Percent {
                let low = g.series.iter().flat_map(|s| s.values.iter().flatten());
                widen(
                    yi,
                    if low.clone().any(|v| *v < 0.0) {
                        -1.0
                    } else {
                        0.0
                    },
                );
                widen(yi, 0.95);
                continue;
            }
            if g.stack == Stack::Sum {
                let n = g.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
                for i in 0..n {
                    let (mut up, mut down) = (0.0, 0.0);
                    for s in &g.series {
                        let v = s.values.get(i).copied().flatten().unwrap_or(0.0);
                        let sum = if v > 0.0 { &mut up } else { &mut down };
                        *sum += v;
                        for (less, more) in s.bars.iter().filter_map(|b| b.reach.get(i)) {
                            widen(yi, *sum - less);
                            widen(yi, *sum + more);
                        }
                    }
                    widen(yi, up);
                    widen(yi, down);
                }
                continue;
            }
            for s in &g.series {
                for v in s.values.iter().flatten() {
                    widen(yi, *v);
                }
                for b in &s.bars {
                    let (values, i) = if b.across {
                        (&s.xs, xi)
                    } else {
                        (&s.values, yi)
                    };
                    for (v, (down, up)) in values.iter().zip(&b.reach) {
                        if let Some(v) = v {
                            widen(i, v - down);
                            widen(i, v + up);
                        }
                    }
                }
                for (x, y) in s.trends.iter().flat_map(|t| &t.points) {
                    widen(yi, *y);
                    if points_(g) {
                        widen(xi, *x);
                    }
                }
                if points_(g) {
                    for v in s.xs.iter().flatten() {
                        widen(xi, *v);
                    }
                }
            }
            if matches!(g.kind, Kind::Bar | Kind::Area) {
                widen(yi, 0.0);
            }
        }
        let code: Vec<String> = all
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let percent = groups
                    .iter()
                    .any(|g| g.stack == Stack::Percent && pair(g, &all).1 == Some(i));
                let source = groups
                    .iter()
                    .filter(|g| pair(g, &all).1 == Some(i))
                    .flat_map(|g| &g.series)
                    .map(|s| s.code.clone())
                    .next()
                    .unwrap_or_default();
                self.axis_code(a, if percent { "0%" } else { &source })
            })
            .collect();

        let (x, y, w, h) = area;
        // A layout by hand says where the plot is, or where it is together
        // with the labels of its axes, but without their titles.
        let given = c(plot, "layout").and_then(|l| c(l, "manualLayout"));
        let inner = given.filter(|l| val(l, "layoutTarget") == Some("inner"));
        let outer = given.filter(|_| inner.is_none());
        let lies = |a: &Axis| matches!(val(a.el, "axPos"), Some("b" | "t"));
        let cats = groups
            .iter()
            .filter(|g| !points_(g))
            .flat_map(|g| &g.series)
            .map(|s| s.values.len().max(s.labels.len()))
            .max()
            .unwrap_or(0)
            .max(1);
        let names: Vec<String> = (0..cats)
            .map(|i| {
                let found = groups
                    .iter()
                    .flat_map(|g| &g.series)
                    .find_map(|s| s.labels.get(i).filter(|l| !l.is_empty()));
                found.cloned().unwrap_or_else(|| (i + 1).to_string())
            })
            .collect();
        let has_names = groups
            .iter()
            .flat_map(|g| &g.series)
            .any(|s| !s.labels.is_empty());
        let names = if has_names {
            names
        } else {
            (1..=cats).map(|i| i.to_string()).collect()
        };

        // An axis of time has a place for every day, month or year.
        let dates = all.iter().find(|a| !a.values).and_then(|a| {
            let series: Vec<&Series> = groups.iter().flat_map(|g| &g.series).collect();
            dates::Dates::of(a.el, &series, cats)
        });
        if dates.is_some() && c(plot, "dTable").is_some() {
            self.page
                .look
                .note("a time axis with a table below it has its points evenly apart");
        }
        let dates = dates.filter(|_| c(plot, "dTable").is_none());
        let places = dates.as_ref().map_or(cats, |d| d.count);
        // Names in groups have a line for each level.
        let levels: &[Vec<(usize, String)>] = groups
            .iter()
            .flat_map(|g| &g.series)
            .map(|s| s.levels.as_slice())
            .find(|l| !l.is_empty())
            .filter(|_| {
                let single = |a: &Axis| !a.values && on(a.el, "noMultiLvlLbl") == Some(true);
                c(plot, "dTable").is_none() && !all.iter().any(single)
            })
            .unwrap_or_default();
        let names: Vec<String> = match levels.first() {
            Some(inner) => {
                let mut own = vec![String::new(); cats];
                for (i, name) in inner.iter().filter(|n| n.0 < cats) {
                    own[*i].clone_from(name);
                }
                own
            }
            None => names,
        };
        let code_of_days = groups
            .iter()
            .flat_map(|g| &g.series)
            .map(|s| s.label_code.as_str())
            .find(|l| !l.is_empty())
            .unwrap_or("General");
        let signs = self.signs;
        let days = |axis: &Axis, look: &Span, long: f64, lies: bool| -> Vec<(f64, String)> {
            let Some(d) = &dates else { return Vec::new() };
            let fits = |all: &[(f64, String)], share: f64| {
                let need = if lies {
                    let wide = |t: &(f64, String)| longest_word(&t.1, look);
                    all.iter().map(wide).fold(0.0, f64::max) + look.size * 0.3
                } else {
                    look.size * 1.1
                };
                share * long >= need
            };
            d.ticks(&dates::code_of(axis, code_of_days), signs, fits)
        };

        // The table below: a row for the names and one for each series.
        let table = c(plot, "dTable").filter(|_| !flat).map(|el| {
            let look = self.style(Some(el), 10.0);
            let keys = on(el, "showKeys") == Some(true);
            let key = if keys { look.size * 0.8 } else { 0.0 };
            let wide = groups
                .iter()
                .flat_map(|g| &g.series)
                .map(|s| text::width(&look, &s.name))
                .fold(0.0, f64::max);
            Below {
                el,
                keys,
                wide: (wide + key + look.size * 0.54).min(w * 0.4),
                row: look.size * 1.45,
                look,
            }
        });
        let listed: usize = groups.iter().map(|g| g.series.len()).sum();

        struct Side {
            axis: usize,
            side: usize,
            look: Span,
            title: Option<(String, Span)>,
            labels: f64,
            /// Whether there are labels, be it within the plot.
            named: bool,
            /// How the title is turned and how deep it is then.
            turn: f64,
            deep: f64,
            /// "Millions" and the like, and the room for it.
            units: Option<(String, Span)>,
            beside: f64,
        }
        // The axes are long enough for whole bubbles: PowerPoint makes the
        // values reach further by the share the largest one has of the chart,
        // and by the air that every axis has.
        let mut airy = vec![0.05; all.len()];
        for g in groups.iter().filter(|g| g.kind == Kind::Bubble) {
            let (xi, yi) = pair(g, &all);
            let scale = bubble_scale(g) / 2.0;
            for k in [xi, yi].into_iter().flatten() {
                let Some((a, b)) = ranges[k].filter(|_| !logs[k] && airy[k] > 0.0) else {
                    continue;
                };
                let span = if b > a { b - a } else { a.abs() };
                let (low, high) = (a - scale * span, b + scale * span);
                // The air alone does not carry an axis over zero.
                let reach = |v: f64, to: f64| if v * to < 0.0 { 0.0 } else { to };
                ranges[k] = Some((
                    reach(low, low - 0.05 * span),
                    reach(high, high + 0.05 * span),
                ));
                airy[k] = 0.0;
            }
        }
        // How many steps an axis has depends on the room for it, and that on
        // its labels. So this is worked out twice.
        let pad = self.pad();
        let mut known: Option<(f64, f64, Vec<f64>)> = None;
        let (plot_area, drawn) = loop {
            let mut widest_of = vec![0.0_f64; all.len()];
            for (i, axis) in all.iter_mut().enumerate() {
                if !axis.values {
                    continue;
                }
                let (lo, hi) = ranges[i].unwrap_or((0.0, 1.0));
                let size = self.style(Some(axis.el), 10.0).size;
                let (wide, tall, label) =
                    known.as_ref().map_or((w, h, 0.0), |k| (k.0, k.1, k.2[i]));
                let room = if lies(axis) {
                    wide / (size * 4.0).max(label + 6.0)
                } else {
                    tall / (size * 1.35)
                };
                let room = if room < 2.5 { 1.0 } else { room.min(10.0) };
                axis.settle(lo, hi, room, airy[i]);
            }
            // Room for the labels and titles of the axes.
            let mut sides = [0.0_f64; 4]; // left, top, right, bottom
            let mut words = [0.0_f64; 4]; // the same without titles
            // The first and the last label reach over the ends of their axis.
            let mut over = 10.7 - pad;
            let mut above = 7.7 + look.size * 0.37 - pad;
            let mut drawn: Vec<Side> = Vec::new();
            for (i, axis) in all.iter().enumerate() {
                let side = side_of(axis, &all);
                // The table is there even if its axis is not.
                let carries = table.is_some()
                    && !axis.values
                    && side == 3
                    && !all[..i].iter().any(|a| !a.values && side_of(a, &all) == 3);
                if !axis.shown && !carries {
                    continue;
                }
                let look = self.style(Some(axis.el), 10.0);
                let hidden = val(axis.el, "tickLblPos") == Some("none");
                let labels = if let Some(t) = table.as_ref().filter(|_| !axis.values && side == 3) {
                    t.row * (listed as f64 + 1.0)
                } else if hidden {
                    0.0
                } else if side % 2 == 1 {
                    let lines = if axis.values {
                        1
                    } else if dates.is_some() {
                        let ticks = days(axis, &look, w * 0.9, true);
                        let room = w * 0.9 / ticks.len().max(1) as f64;
                        let lines = |t: &(f64, String)| wrapped(&t.1, &look, room).len();
                        ticks.iter().map(lines).max().unwrap_or(1).min(3)
                    } else {
                        let room = w * 0.9 / cats as f64;
                        names
                            .iter()
                            .take(200)
                            .map(|n| wrapped(n, &look, room).len())
                            .max()
                            .unwrap_or(1)
                            .min(3)
                    };
                    if axis.values && side == 3 {
                        let last = axis.high / axis.unit;
                        let last = text::width(&look, &show(last, &code[i], self.signs));
                        over = over.max(9.6 - pad + last / 2.0);
                        widest_of[i] = last;
                    }
                    let more = if axis.values {
                        0
                    } else {
                        levels.len().saturating_sub(1)
                    };
                    let full =
                        9.0 - pad + look.size * (0.15 + 1.2 * lines as f64 + PITCH.1 * more as f64);
                    // What lies within the plot needs no room beside it.
                    let other = all
                        .iter()
                        .find(|a| val(axis.el, "crossAx").is_some_and(|id| id == a.id));
                    let inside = match (other, &known) {
                        (Some(o), Some(k))
                            if o.values
                                && side == 3
                                && matches!(val(axis.el, "tickLblPos"), None | Some("nextTo"))
                                && matches!(val(axis.el, "crosses"), None | Some("autoZero")) =>
                        {
                            o.at(o.zero()).clamp(0.0, 1.0) * k.1
                        }
                        _ => 0.0,
                    };
                    (full - inside).max(0.0)
                } else {
                    if axis.values && side == 0 {
                        above = above.max(7.7 + look.size * 0.37 - pad);
                    }
                    let widest = if axis.values {
                        axis.ticks()
                            .iter()
                            .map(|v| {
                                text::width(&look, &show(*v / axis.unit, &code[i], self.signs))
                            })
                            .fold(0.0, f64::max)
                    } else if dates.is_some() {
                        days(axis, &look, h * 0.9, false)
                            .iter()
                            .map(|t| text::width(&look, &t.1))
                            .fold(0.0, f64::max)
                    } else {
                        names
                            .iter()
                            .take(500)
                            .map(|n| text::width(&look, n))
                            .fold(0.0, f64::max)
                    };
                    let more = if axis.values {
                        0
                    } else {
                        levels.len().saturating_sub(1)
                    };
                    widest.min(w * 0.4) + look.size * (1.0 + PITCH.0 * more as f64) + 5.2 - pad
                };
                let title = self.heading(c(axis.el, "title"), true);
                // Beside the chart a title runs upwards unless it says otherwise.
                let mut turn = if side.is_multiple_of(2) { -90.0 } else { 0.0 };
                if let Some(t) = c(axis.el, "title") {
                    t.walk(&mut |e| {
                        if e.is(ns::A, "bodyPr")
                            && let Some(r) = number(e, "rot").filter(|r| r.is_finite())
                        {
                            turn = r / 60_000.0;
                        }
                    });
                }
                let units = self.units(axis);
                let beside = units.as_ref().map_or(0.0, |(_, look)| look.size * 1.5);
                let deep = title.as_ref().map_or(0.0, |(text, look)| {
                    if side.is_multiple_of(2) && turn.abs() < 1.0 {
                        (text::width(look, text) + 9.0).min(w * 0.4)
                    } else {
                        look.size * 1.17 + 9.0
                    }
                });
                let own = labels + beside + deep;
                sides[side] = sides[side].max(own);
                words[side] = words[side].max(labels);
                drawn.push(Side {
                    axis: i,
                    side,
                    look,
                    title,
                    labels,
                    named: !hidden,
                    turn,
                    deep,
                    units,
                    beside,
                });
            }
            if let Some(t) = &table {
                sides[0] = sides[0].max(t.wide);
                words[0] = words[0].max(t.wide);
            }
            let of = |l: &Element, n: &str, usual: f64| {
                num(l, n)
                    .filter(|v| v.is_finite())
                    .unwrap_or(usual)
                    .clamp(0.0, 1.0)
            };
            let plot_area: Area = match (inner, outer) {
                (None, Some(l)) => {
                    let (x, y) = (of(l, "x", 0.0) * self.w, of(l, "y", 0.0) * self.h);
                    let (w, h) = (of(l, "w", 1.0) * self.w, of(l, "h", 1.0) * self.h);
                    (
                        x + words[0].max(over),
                        y + words[1].max(above),
                        (w - words[0].max(over) - words[2]).max(1.0),
                        (h - words[1].max(above) - words[3].max(over)).max(1.0),
                    )
                }
                (Some(l), _) => {
                    let of = |n: &str, usual: f64| of(l, n, usual);
                    (
                        of("x", 0.1) * self.w,
                        of("y", 0.1) * self.h,
                        of("w", 0.8) * self.w,
                        of("h", 0.8) * self.h,
                    )
                }
                (None, None) => (
                    x + sides[0].max(over),
                    y + sides[1].max(above),
                    (w - sides[0].max(over) - sides[2].max(over)).max(1.0),
                    (h - sides[1].max(above) - sides[3].max(over)).max(1.0),
                ),
            };
            if known.is_some() {
                break (plot_area, drawn);
            }
            known = Some((plot_area.2, plot_area.3, widest_of));
        };
        let (px, py, pw, ph) = plot_area;
        if c(plot, "spPr").and_then(fill_of).is_none()
            && let Some(field) = self.number.field(&self.page.look)
        {
            self.rect(plot_area, &Fill::Solid(field));
        }
        self.frame(c(plot, "spPr"), plot_area);

        // Where a category begins, as a share of its axis. Lines and areas
        // alone may reach from edge to edge.
        let edge = all
            .iter()
            .filter(|a| a.values)
            .any(|a| match val(a.el, "crossBetween") {
                Some(how) => how == "midCat",
                None => groups.iter().all(|g| g.kind == Kind::Area),
            })
            && !groups.iter().any(|g| g.kind == Kind::Bar);
        let turned = all.iter().find(|a| !a.values).is_some_and(|a| a.reversed);
        let share_of = |place: f64, shift: f64| {
            if edge && places > 1 {
                place / (places as f64 - 1.0)
            } else {
                (place + 0.5 + shift) / places as f64
            }
        };
        let cat_at = |i: usize, shift: f64| {
            let i = match &dates {
                Some(d) => d.place(i).unwrap_or(0.0),
                None => i as f64,
            };
            let t = share_of(i, shift);
            if turned { 1.0 - t } else { t }
        };

        // Grid lines, beneath everything.
        let wanted = all
            .iter()
            .flat_map(|a| [(a, "minorGridlines"), (a, "majorGridlines")]);
        for (axis, kind) in wanted {
            let minor = kind == "minorGridlines";
            let Some(g) = c(axis.el, kind) else {
                continue;
            };
            let Some(line) = self.thin(c(g, "spPr")) else {
                continue;
            };
            let at: Vec<f64> = if minor {
                if let Some(base) = axis.log {
                    // Between two powers the ones, twos and so on.
                    let each = (base.round() as usize).clamp(2, 10);
                    axis.ticks()
                        .iter()
                        .flat_map(|v| (2..each).map(move |k| v * k as f64))
                        .filter(|v| *v < axis.high)
                        .take(MAX_TICKS * 4)
                        .map(|v| axis.at(v))
                        .collect()
                } else if axis.values {
                    let mut fine = axis.clone();
                    fine.step = num(axis.el, "minorUnit")
                        .filter(|s| *s > 0.0 && *s < axis.step)
                        .unwrap_or(axis.step / 5.0);
                    fine.ticks().iter().map(|v| axis.at(*v)).collect()
                } else if dates.is_some() {
                    (0..=places)
                        .filter(|_| places <= MAX_TICKS)
                        .map(|i| i as f64 / places as f64)
                        .collect()
                } else {
                    // In the middle of each category.
                    (0..cats.min(MAX_TICKS))
                        .map(|i| (i as f64 + 0.5) / cats as f64)
                        .collect()
                }
            } else if axis.values {
                axis.ticks().iter().map(|v| axis.at(*v)).collect()
            } else if dates.is_some() {
                let long = if lies(axis) { pw } else { ph };
                let look = self.style(Some(axis.el), 10.0);
                let mut at: Vec<f64> = days(axis, &look, long, lies(axis))
                    .iter()
                    .map(|(i, _)| share_of(*i, -0.5))
                    .collect();
                if !edge {
                    at.push(1.0);
                }
                if turned {
                    at.iter_mut().for_each(|t| *t = 1.0 - *t);
                }
                at
            } else {
                (0..=cats.min(MAX_TICKS))
                    .map(|i| i as f64 / cats as f64)
                    .collect()
            };
            let mut o = Outline::default();
            for t in at {
                let (a, b) = if lies(axis) {
                    let x = px + pw * t;
                    ((x, py), (x, py + ph))
                } else {
                    let y = py + ph * (1.0 - t);
                    ((px, y), (px + pw, y))
                };
                o.0.extend([Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
            }
            self.page.chart_line(&o, &self.m, &line);
        }

        // The charts: areas beneath bars beneath lines.
        let mut labels: Vec<(String, f64, f64, f64, Span)> = Vec::new();
        let rank = |k: Kind| match k {
            Kind::Area => 0,
            Kind::Bar => 1,
            _ => 2,
        };
        let mut order: Vec<&Group> = groups.iter().collect();
        order.sort_by_key(|g| rank(g.kind));
        for g in order {
            let (xi, yi) = pair(g, &all);
            let Some(axis) = yi.map(|i| all[i].clone()) else {
                continue;
            };
            self.unit = axis.unit;
            let x_axis = xi.map(|i| all[i].clone());
            let count = g.series.len().max(1) as f64;
            let mut up = vec![0.0_f64; cats];
            let mut down = vec![0.0_f64; cats];
            let totals: Vec<f64> = (0..cats)
                .map(|i| {
                    g.series
                        .iter()
                        .filter_map(|s| s.values.get(i).copied().flatten())
                        .map(f64::abs)
                        .sum::<f64>()
                        .max(1.0e-300)
                })
                .collect();
            let gap = num(g.el, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) / 100.0;
            let stacked = g.stack != Stack::No;
            let lap = if stacked {
                1.0
            } else {
                num(g.el, "overlap").unwrap_or(0.0).clamp(-100.0, 100.0) / 100.0
            };
            let slots = if stacked {
                1.0
            } else {
                count - lap * (count - 1.0)
            };
            let thick = 1.0 / (slots + gap);
            let vary = g.series.len() == 1 && on(g.el, "varyColors") == Some(true);
            let biggest = biggest(g);
            let mut every: Vec<Vec<Option<(f64, f64)>>> = Vec::new();
            let mut reaches: Vec<Reaches> = Vec::new();
            // Where a value lies on the slide, for the lines that reach from
            // the points.
            let end_of = |across: bool| {
                let (axis, x_axis) = (&axis, &x_axis);
                move |v: f64| match x_axis {
                    Some(a) if across => px + pw * a.at(v).clamp(0.0, 1.0),
                    _ if flat => px + pw * axis.at(v).clamp(0.0, 1.0),
                    _ => py + ph * (1.0 - axis.at(v).clamp(0.0, 1.0)),
                }
            };
            for (n, s) in g.series.iter().enumerate() {
                if self.page.canvas.late() {
                    return;
                }
                // Where each value lies on its axis, after what is below it.
                let mut reached: Vec<Option<f64>> = Vec::new();
                self.begin(s);
                // The points of the series on the slide, and what is below.
                let mut tops: Vec<Option<(f64, f64)>> = Vec::new();
                let mut feet: Vec<(f64, f64)> = Vec::new();
                let total = if points_(g) { s.values.len() } else { cats };
                for i in 0..total {
                    if self.page.canvas.late() {
                        return;
                    }
                    let value = s.values.get(i).copied().flatten();
                    // What has no date has no place.
                    let value = value.filter(|_| {
                        points_(g) || dates.as_ref().is_none_or(|d| d.place(i).is_some())
                    });
                    let empty = dates.is_some();
                    let Some(value) = value.or((g.kind == Kind::Area && !empty).then_some(0.0))
                    else {
                        tops.push(None);
                        reached.push(None);
                        feet.push((0.0, 0.0));
                        continue;
                    };
                    if points_(g) {
                        let Some(xa) = &x_axis else { break };
                        // Without numbers the points are counted.
                        let v = s.xs.get(i).copied().flatten().unwrap_or(i as f64 + 1.0);
                        let p = (px + pw * xa.at(v), py + ph * (1.0 - axis.at(value)));
                        tops.push(Some(p));
                        reached.push(Some(value));
                        feet.push(p);
                        continue;
                    }
                    let v = if g.stack == Stack::Percent {
                        value / totals[i]
                    } else {
                        value
                    };
                    let (from, to) = if stacked {
                        let sum = if v >= 0.0 { &mut up[i] } else { &mut down[i] };
                        let from = *sum;
                        *sum += v;
                        (from, *sum)
                    } else {
                        (axis.zero(), v)
                    };
                    let (a, b) = (axis.at(from).clamp(0.0, 1.0), axis.at(to).clamp(0.0, 1.0));
                    reached.push(Some(to));
                    if g.kind != Kind::Bar {
                        let x = px + pw * cat_at(i, 0.0);
                        tops.push(Some((x, py + ph * (1.0 - b))));
                        feet.push((x, py + ph * (1.0 - a)));
                        continue;
                    }
                    let shift = if stacked {
                        0.0
                    } else {
                        (n as f64 - (count - 1.0) / 2.0) * thick * (1.0 - lap)
                    };
                    let mid = cat_at(i, shift);
                    let rect = if flat {
                        // The first category is at the bottom.
                        let t = thick * ph / places as f64;
                        let y = py + ph * (1.0 - mid) - t / 2.0;
                        (px + pw * a.min(b), y, pw * (a - b).abs(), t)
                    } else {
                        let t = thick * pw / places as f64;
                        let x = px + pw * mid - t / 2.0;
                        (x, py + ph * (1.0 - a.max(b)), t, ph * (a - b).abs())
                    };
                    tops.push(Some(if flat {
                        (px + pw * b, rect.1 + rect.3 / 2.0)
                    } else {
                        (rect.0 + rect.2 / 2.0, py + ph * (1.0 - b))
                    }));
                    let inverted = value < 0.0 && self.inverts(s, i);
                    let fill = if inverted {
                        self.paper()
                    } else {
                        self.fill_for(s, i, vary)
                    };
                    self.rect(rect, &fill);
                    let edge = self.edge_for(s, i);
                    let edge = edge.or_else(|| self.thin(None).filter(|_| inverted));
                    if let Some(l) = edge {
                        let o = Outline::rect(rect.0, rect.1, rect.2, rect.3);
                        self.page.chart_line(&o, &self.m, &l);
                    }
                    if labels.len() < MAX_LABELS
                        && let Some((text, look, place)) =
                            self.label(g, s, i, Some(value.abs() / totals[i]))
                    {
                        let place = place
                            .unwrap_or_else(|| if stacked { "ctr" } else { "outEnd" }.to_owned());
                        let off = look.size * if flat { 0.4 } else { 0.75 };
                        let sign = if b >= a { 1.0 } else { -1.0 };
                        let (t, gap, side) = match place.as_str() {
                            "ctr" => ((a + b) / 2.0, 0.0, 0.5),
                            "inEnd" => (b, -off * sign, if sign > 0.0 { 1.0 } else { 0.0 }),
                            "inBase" => (a, off * sign, if sign > 0.0 { 0.0 } else { 1.0 }),
                            _ => (b, off * sign, if sign > 0.0 { 0.0 } else { 1.0 }),
                        };
                        labels.push(if flat {
                            (text, px + pw * t + gap, rect.1 + rect.3 / 2.0, side, look)
                        } else {
                            (
                                text,
                                rect.0 + rect.2 / 2.0,
                                py + ph * (1.0 - t) - gap,
                                0.5,
                                look,
                            )
                        });
                    }
                }
                let order: Vec<usize> = match &dates {
                    Some(d) if !points_(g) => {
                        let mine = |i: &&usize| **i < tops.len() && d.place(**i).is_some();
                        d.order.iter().filter(mine).copied().collect()
                    }
                    _ => (0..tops.len()).collect(),
                };
                match g.kind {
                    Kind::Area => {
                        let there = order.iter().filter(|i| tops[**i].is_some());
                        let mut ring: Vec<(f64, f64)> =
                            order.iter().filter_map(|i| tops[*i]).collect();
                        ring.extend(there.rev().map(|i| feet[*i]));
                        let o = Outline::polygon(&ring);
                        let fill = self.fill_for(s, usize::MAX, false);
                        let at = self.m.then_inner(Matrix::shift(px, py));
                        let back = Matrix::shift(-px, -py);
                        let moved = o.moved(&back);
                        self.page.chart_fill(&moved, &at, &fill, pw, ph);
                        if let Some(l) = self.line_for(c(s.el, "spPr"), None, 0.75) {
                            self.page.chart_line(&o, &self.m, &l);
                        }
                    }
                    Kind::Line | Kind::Scatter => {
                        let bare = val(g.el, "scatterStyle") == Some("marker");
                        let usual = (!bare).then(|| self.accent(s.index));
                        let spans = val(self.root_chart(), "dispBlanksAs") == Some("span");
                        if let Some(l) = self.line_for(c(s.el, "spPr"), usual, self.wide()) {
                            // A line that does not say so is round.
                            let round = on(s.el, "smooth").unwrap_or(g.kind == Kind::Line);
                            let sorted: Vec<_> = order.iter().map(|i| tops[*i]).collect();
                            let o = curve(&sorted, round, spans);
                            self.page.chart_line(&o, &self.m, &l);
                        }
                    }
                    Kind::Bubble => {
                        let round = on(s.el, "bubble3D").or_else(|| on(g.el, "bubble3D"));
                        for (i, p) in tops.iter().enumerate() {
                            let r = bubble(g, s, i, biggest, self.w.min(self.h));
                            let Some((x, y)) = p else { continue };
                            let o = Outline::ellipse(0.0, 0.0, 2.0 * r, 2.0 * r);
                            let at = self.m.then_inner(Matrix::shift(x - r, y - r));
                            let fill = self.fill_for(s, i, vary);
                            if round == Some(true)
                                && let Fill::Solid(color) = fill
                            {
                                self.ball((*x, *y), r, color);
                                continue;
                            }
                            self.page.chart_fill(&o, &at, &fill, 2.0 * r, 2.0 * r);
                            if let Some(l) = self.edge_for(s, i) {
                                self.page.chart_line(&o, &at, &l);
                            }
                        }
                    }
                    _ => {}
                }
                self.end(s);
                // Along the axis of the values, and across.
                let along = |v: f64| axis.at(v).clamp(0.0, 1.0);
                let sideways = |v: f64| match &x_axis {
                    Some(a) if points_(g) => a.at(v).clamp(0.0, 1.0),
                    _ if dates.is_some() => {
                        share_of(dates.as_ref().map_or(0.0, |d| d.place_of(v)), 0.0)
                    }
                    _ if edge && cats > 1 => (v - 1.0) / (cats as f64 - 1.0),
                    _ => (v - 0.5) / cats as f64,
                };
                let place = |x: f64, y: f64| {
                    let x = sideways(x);
                    let x = if turned && !points_(g) { 1.0 - x } else { x };
                    let x = x.clamp(0.0, 1.0);
                    if flat {
                        (px + pw * along(y), py + ph * (1.0 - x))
                    } else {
                        (px + pw * x, py + ph * (1.0 - along(y)))
                    }
                };
                for t in &s.trends {
                    self.trend(t, s, &place);
                }
                for bars in &s.bars {
                    let scale = |i: usize| match g.stack {
                        Stack::Percent => 1.0 / totals.get(i).copied().unwrap_or(1.0),
                        _ => 1.0,
                    };
                    let reach = bars.reach.iter().enumerate();
                    reaches.push(Reaches {
                        bars,
                        reach: reach
                            .map(|(i, (a, b))| (a * scale(i), b * scale(i)))
                            .collect(),
                        values: if bars.across {
                            s.xs.clone()
                        } else {
                            reached.clone()
                        },
                        tops: tops.clone(),
                        lying: flat || bars.across,
                    });
                }
                // Those of bars come after all of them, so that none hides
                // them; those of lines beneath the signs of their points.
                if g.kind != Kind::Bar {
                    for r in std::mem::take(&mut reaches) {
                        self.error_bars(&r, plot_area, &end_of(r.bars.across));
                    }
                }
                every.push(tops.clone());
                if g.kind == Kind::Bar {
                    continue;
                }
                for (i, p) in tops.iter().enumerate() {
                    if self.page.canvas.late() {
                        return;
                    }
                    let Some(p) = p else { continue };
                    let mut far = 0.0;
                    if matches!(g.kind, Kind::Line | Kind::Scatter)
                        && let Some(mark) = self.marker(g, s, i)
                    {
                        far = mark.size / 2.0;
                        self.dot(&mark, *p);
                    }
                    if labels.len() < MAX_LABELS
                        && let Some((text, look, place)) = self.label(g, s, i, None)
                    {
                        let usual = if g.kind == Kind::Line { "r" } else { "ctr" };
                        let off = far + look.size * 0.75;
                        let (dx, dy, side) = match place.as_deref().unwrap_or(usual) {
                            "t" => (0.0, -off, 0.5),
                            "b" => (0.0, off, 0.5),
                            "l" => (-off * 0.7, 0.0, 1.0),
                            "r" => (off * 0.7, 0.0, 0.0),
                            _ => (0.0, 0.0, 0.5),
                        };
                        labels.push((text, p.0 + dx, p.1 + dy, side, look));
                    }
                }
            }
            for r in &reaches {
                self.error_bars(r, plot_area, &end_of(r.bars.across));
            }
            if !flat {
                let foot = py + ph * (1.0 - axis.at(axis.zero()).clamp(0.0, 1.0));
                self.between(g, &every, foot, (px, pw, places));
            }
        }

        // The axes over them.
        for d in &drawn {
            let axis = &all[d.axis];
            let lies = d.side % 2 == 1;
            // An axis crosses the other one where that one says.
            let other = all
                .iter()
                .find(|a| val(axis.el, "crossAx").is_some_and(|id| id == a.id));
            let outer = match d.side {
                0 => px,
                1 => py,
                2 => px + pw,
                _ => py + ph,
            };
            // The end of the other axis that this one crosses at.
            let end = |high: bool| match (lies, high != other.is_some_and(|o| o.reversed)) {
                (true, true) => py,
                (true, false) => py + ph,
                (false, true) => px + pw,
                (false, false) => px,
            };
            let crossing = match (val(axis.el, "crosses"), other) {
                (Some("autoZero") | None, Some(o)) if o.values => {
                    let t = o.at(o.zero()).clamp(0.0, 1.0);
                    if lies {
                        py + ph * (1.0 - t)
                    } else {
                        px + pw * t
                    }
                }
                (Some("max"), Some(_)) => end(true),
                (Some("min" | "autoZero") | None, Some(_)) => end(false),
                _ => outer,
            };
            if let Some(line) = self.thin(c(axis.el, "spPr")).filter(|_| axis.shown) {
                let o = if lies {
                    Outline(vec![
                        Step::Move(px, crossing),
                        Step::Line(px + pw, crossing),
                    ])
                } else {
                    Outline(vec![
                        Step::Move(crossing, py),
                        Step::Line(crossing, py + ph),
                    ])
                };
                self.page.chart_line(&o, &self.m, &line);
            }
            // Labels stand at the edge, or beside the axis if it crosses
            // within; then they follow it.
            let low = matches!(val(axis.el, "tickLblPos"), Some("low" | "high"));
            let base = if low { outer } else { crossing };
            let gap = d.look.size * 0.5;
            let aside = (d.look.size - 2.8).max(d.look.size * 0.4);
            if let Some(t) = table.as_ref().filter(|_| !axis.values && d.side == 3) {
                self.below(t, groups, &names, plot_area, &cat_at);
            } else if d.named {
                if axis.values {
                    for v in axis.ticks() {
                        let text = show(v / axis.unit, &code[d.axis], self.signs);
                        let t = axis.at(v);
                        let (x, y, side) = match d.side {
                            0 => (base - aside, py + ph * (1.0 - t), 1.0),
                            2 => (base + aside, py + ph * (1.0 - t), 0.0),
                            1 => (px + pw * t, base - gap - d.look.size * 0.5, 0.5),
                            _ => (px + pw * t, base + gap + d.look.size * 0.5, 0.5),
                        };
                        self.say(&text, x, y, side, &d.look);
                    }
                } else if dates.is_some() {
                    let long = if lies { pw } else { ph };
                    let ticks = days(axis, &d.look, long, lies);
                    let each = long / ticks.len().max(1) as f64;
                    let tall = d.look.size * 1.2;
                    for (i, text) in &ticks {
                        let t = share_of(*i, 0.0);
                        let t = if turned { 1.0 - t } else { t };
                        if !lies {
                            let y = py + ph * (1.0 - t);
                            let (x, side) = if d.side == 0 {
                                (base - aside, 1.0)
                            } else {
                                (base + aside, 0.0)
                            };
                            self.say(text, x, y, side, &d.look);
                            continue;
                        }
                        let lines = wrapped(text, &d.look, each);
                        let shown = lines.len().min(3);
                        let first = if d.side == 1 {
                            base - gap - d.look.size * 0.5 - tall * (shown - 1) as f64
                        } else {
                            base + gap + d.look.size * 0.5
                        };
                        for (k, line) in lines.iter().take(shown).enumerate() {
                            self.say(line, px + pw * t, first + tall * k as f64, 0.5, &d.look);
                        }
                    }
                } else {
                    let long = if lies { pw } else { ph };
                    let each = long / cats as f64;
                    // Where labels would touch, only every second or third.
                    let need = if lies {
                        names
                            .iter()
                            .take(500)
                            .chain(names.iter().rev().take(500))
                            .map(|n| longest_word(n, &d.look))
                            .fold(0.0, f64::max)
                            + d.look.size * 0.3
                    } else {
                        d.look.size * 1.1
                    };
                    let skip = num(axis.el, "tickLblSkip")
                        .unwrap_or_else(|| (need / each).ceil())
                        .min(cats as f64)
                        .max(1.0) as usize;
                    for i in (0..cats).step_by(skip) {
                        let t = cat_at(i, 0.0);
                        match d.side {
                            0 | 2 => {
                                let y = py + ph * (1.0 - t);
                                let (x, side) = if d.side == 0 {
                                    (base - aside, 1.0)
                                } else {
                                    (base + aside, 0.0)
                                };
                                let lines = wrapped(&names[i], &d.look, d.labels.max(d.look.size));
                                self.say_lines(&lines.join("\n"), x, y, side, &d.look);
                            }
                            _ => {
                                let lines = wrapped(&names[i], &d.look, each * skip as f64 * 0.95);
                                let tall = d.look.size * 1.2;
                                let shown = lines.len().min(3);
                                // Above the chart the last line stands at it.
                                let first = if d.side == 1 {
                                    base - gap - d.look.size * 0.5 - tall * (shown - 1) as f64
                                } else {
                                    base + gap + d.look.size * 0.5
                                };
                                for (k, line) in lines.iter().take(shown).enumerate() {
                                    let y = first + tall * k as f64;
                                    self.say(line, px + pw * t, y, 0.5, &d.look);
                                }
                            }
                        }
                    }
                }
            }
            if !axis.values && d.named && levels.len() > 1 {
                let size = d.look.size;
                let line = self.thin(c(axis.el, "spPr")).filter(|_| axis.shown);
                let place = |i: usize| {
                    let t = share_of(i as f64, if edge { 0.0 } else { -0.5 }).min(1.0);
                    if turned { 1.0 - t } else { t }
                };
                // How far the middle of the first group of names is from the
                // axis, and how far each reaches beyond its middle.
                let widest = names.iter().take(500).map(|n| text::width(&d.look, n));
                let (first, pitch) = if lies {
                    let each = pw / cats as f64 * 0.95;
                    let rows = names
                        .iter()
                        .take(500)
                        .map(|n| wrapped(n, &d.look, each).len());
                    let rows = rows.max().unwrap_or(1).min(3) as f64;
                    (
                        gap + size * (0.5 + 1.2 * (rows - 1.0) + PITCH.1),
                        PITCH.1 * size,
                    )
                } else {
                    let widest = widest.fold(0.0, f64::max).min(d.labels);
                    (aside + widest + size * 1.45, PITCH.0 * size)
                };
                let out = if matches!(d.side, 0 | 1) { -1.0 } else { 1.0 };
                let mut o = Outline::default();
                let mut part = |t: f64, far: f64| {
                    let far = base + out * far;
                    let (a, b) = if lies {
                        ((px + pw * t, base), (px + pw * t, far))
                    } else {
                        let y = py + ph * (1.0 - t);
                        ((base, y), (far, y))
                    };
                    o.0.extend([Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
                };
                let end = |k: usize| first + pitch * k as f64 + size * 0.6;
                for t in [0.0, 1.0] {
                    part(t, end(levels.len() - 2));
                }
                let mut left = MAX_LABELS;
                for (k, level) in levels[1..].iter().enumerate() {
                    let middle = base + out * (first + pitch * k as f64);
                    for (n, (from, name)) in level.iter().enumerate().take(left) {
                        if *from >= cats || self.page.canvas.late() {
                            break;
                        }
                        let to = level.get(n + 1).map_or(cats, |l| l.0.min(cats));
                        let (a, b) = (place(*from), place(to));
                        if *from > 0 {
                            part(a, end(k));
                        }
                        let t = f64::midpoint(a, b);
                        if lies {
                            self.say(name, px + pw * t, middle, 0.5, &d.look);
                        } else {
                            let y = py + ph * (1.0 - t);
                            let keep = self.m;
                            self.m = self.m.then_inner(Matrix::turn(-90.0, middle, y));
                            self.say(name, middle, y, 0.5, &d.look);
                            self.m = keep;
                        }
                    }
                    left = left.saturating_sub(level.len());
                }
                if let Some(line) = line {
                    self.page.chart_line(&o, &self.m, &line);
                }
            }
            if let Some((text, look)) = &d.units {
                let far = d.labels + look.size * 0.85;
                let wide = text::width(look, text);
                let end = look.size * 0.35;
                match d.side {
                    0 | 2 => {
                        let x = if d.side == 0 { px - far } else { px + pw + far };
                        let y = py + end + wide / 2.0;
                        let keep = self.m;
                        self.m = self.m.then_inner(Matrix::turn(-90.0, x, y));
                        self.say(text, x, y, 0.5, look);
                        self.m = keep;
                    }
                    1 => self.say(text, px + pw - end, py - far, 1.0, look),
                    _ => self.say(text, px + pw - end, py + ph + far, 1.0, look),
                }
            }
            if let Some((text, look)) = &d.title {
                let far = if d.side % 2 == 0 && d.turn.abs() < 1.0 {
                    d.labels + d.beside + d.deep / 2.0
                } else {
                    d.labels + pad + d.beside + look.size * 0.52 - 2.5
                };
                match d.side {
                    0 | 2 => {
                        let x = if d.side == 0 { px - far } else { px + pw + far };
                        let turn = d.turn;
                        let keep = self.m;
                        self.m = self.m.then_inner(Matrix::turn(turn, x, py + ph / 2.0));
                        self.say(text, x, py + ph / 2.0, 0.5, look);
                        self.m = keep;
                    }
                    1 => self.say(text, px + pw / 2.0, py - far, 0.5, look),
                    _ => self.say(text, px + pw / 2.0, py + ph + far, 0.5, look),
                }
            }
        }
        if labels.len() == MAX_LABELS {
            self.page
                .look
                .note("a chart has too many labels; the last ones are missing");
        }
        for (text, x, y, side, look) in labels {
            self.say_lines(&text, x, y, side, &look);
        }
    }

    fn root_chart(&self) -> &'e Element {
        c(self.root, "chart").unwrap_or(self.root)
    }

    /// Draws a trend line and what it says.
    fn trend(&mut self, t: &Trend, s: &Series, place: &dyn Fn(f64, f64) -> (f64, f64)) {
        let Some(last) = t.points.last() else { return };
        let line: Vec<Option<(f64, f64)>> =
            t.points.iter().map(|p| Some(place(p.0, p.1))).collect();
        if let Some(l) = self.line_for(
            c(t.el, "spPr"),
            Some(self.accent(s.index)),
            self.wide() / 2.0,
        ) {
            self.page
                .chart_line(&curve(&line, false, true), &self.m, &l);
        }
        let label = c(t.el, "trendlineLbl");
        let look = self.style(label, 10.0);
        let wide = |row: &[trend::Piece]| -> f64 {
            row.iter()
                .map(|(t, up)| text::width(&look, t) * if *up { 0.66 } else { 1.0 })
                .sum()
        };
        // Long equations go on in another line.
        let mut says: Vec<Vec<trend::Piece>> = Vec::new();
        for row in &t.says {
            let mut line: Vec<trend::Piece> = Vec::new();
            for (text, up) in row {
                for word in text.split_inclusive(' ') {
                    let next = wide(&line) + wide(&[(word.trim_end().to_owned(), *up)]);
                    let breaks = line.last().is_some_and(|l| l.0.ends_with(' '));
                    if next > self.w * 0.55 && breaks {
                        says.push(std::mem::take(&mut line));
                    }
                    line.push((word.to_owned(), *up));
                }
            }
            says.push(line);
        }
        let Some(count) = says.len().checked_sub(1) else {
            return;
        };
        let most = says.iter().map(|r| wide(r)).fold(0.0, f64::max);
        let end = place(last.0, last.1);
        // It ends shortly before the end of the line, unless it was moved.
        let moved = |n: &str| {
            let by = label
                .and_then(|l| c(l, "layout"))
                .and_then(|l| c(l, "manualLayout"))
                .and_then(|l| num(l, n));
            by.unwrap_or(0.0).clamp(-1.0, 1.0)
        };
        let x = end.0 - look.size * 0.9 - most / 2.0 + moved("x") * self.w;
        let x = x.max(most / 2.0).min(self.w - most / 2.0);
        let tall = look.size * 1.2;
        let y = end.1 - tall * count as f64 / 2.0 + moved("y") * self.h;
        for (i, row) in says.iter().enumerate() {
            let mut at = x - wide(row) / 2.0;
            let y = y + tall * i as f64;
            for (text, up) in row {
                let mut own = look.clone();
                let mut lift = 0.0;
                if *up {
                    own.size *= 0.66;
                    lift = look.size * 0.35;
                }
                self.say(text, at, y - lift, 0.0, &own);
                at += text::width(&own, text);
            }
        }
    }

    /// Lines with caps that reach to both sides of the points.
    fn error_bars(&mut self, r: &Reaches, within: Area, end: &dyn Fn(f64) -> f64) {
        let Reaches {
            bars,
            reach,
            values,
            tops,
            lying,
        } = r;
        let lying = *lying;
        let (low, high) = if lying {
            (within.1, within.1 + within.3)
        } else {
            (within.0, within.0 + within.2)
        };
        let Some(line) = self.thin(c(bars.el, "spPr")) else {
            return;
        };
        let bare = on(bars.el, "noEndCap") == Some(true);
        let cap = if bare { 0.0 } else { 3.0 };
        let mut o = Outline::default();
        let mut add = |from: (f64, f64), to: (f64, f64)| {
            let turn = |p: (f64, f64)| if lying { (p.1, p.0) } else { p };
            let (from, to) = (turn(from), turn(to));
            o.0.extend([Step::Move(from.0, from.1), Step::Line(to.0, to.1)]);
        };
        for ((p, v), (down, above)) in tops.iter().zip(values).zip(reach) {
            let (Some(p), Some(v)) = (p, v) else {
                continue;
            };
            if *down == 0.0 && *above == 0.0 {
                continue;
            }
            let side = if lying { p.1 } else { p.0 };
            let (from, to) = (end(v - down), end(v + above));
            add((side, from), (side, to));
            for (at, long) in [(from, down), (to, above)] {
                if *long != 0.0 && cap > 0.0 {
                    add(((side - cap).max(low), at), ((side + cap).min(high), at));
                }
            }
        }
        if !o.0.is_empty() {
            self.page.chart_line(&o, &self.m, &line);
        }
    }

    /// A bubble as a ball with light on it: discs, each a little smaller and
    /// nearer to the brightest place.
    fn ball(&mut self, (x, y): (f64, f64), r: f64, [red, green, blue, alpha]: Rgba) {
        if alpha < 255 {
            let o = Outline::ellipse(x - r, y - r, 2.0 * r, 2.0 * r);
            let fill = Fill::Solid([red, green, blue, alpha]);
            return self.page.chart_fill(&o, &self.m, &fill, 2.0 * r, 2.0 * r);
        }
        let count = (r * 1.5).clamp(8.0, 32.0) as usize;
        for k in 0..count {
            let t = k as f64 / (count as f64 - 1.0);
            let own = r * (1.0 - t * 0.97);
            let at = (x - r * 0.15 * t, y - r * 0.33 * t);
            // Dark at the edge, its own colour within, a light spot.
            let by = if t < 0.45 {
                0.3 + 0.7 * (t / 0.45).powf(0.8)
            } else {
                1.0 + 0.15 * ((t - 0.45) / 0.35).min(1.0)
            };
            let white = ((t - 0.62) / 0.38).max(0.0) * 0.55;
            let f = |v: u8| {
                let v = (f64::from(v) * by).min(255.0);
                (v + (255.0 - v) * white).round() as u8
            };
            let o = Outline::ellipse(at.0 - own, at.1 - own, 2.0 * own, 2.0 * own);
            let fill = Fill::Solid([f(red), f(green), f(blue), 255]);
            self.page
                .chart_fill(&o, &self.m, &fill, 2.0 * own, 2.0 * own);
        }
    }

    /// Whether a bar below zero is shown empty.
    fn inverts(&self, s: &Series, i: usize) -> bool {
        let own = s.own.get(&i).and_then(|p| on(p, "invertIfNegative"));
        own.or_else(|| on(s.el, "invertIfNegative")).unwrap_or(true)
    }

    fn paper(&self) -> Fill {
        let [r, g, b] = self.page.look.slot("lt1").unwrap_or([255; 3]);
        Fill::Solid([r, g, b, 255])
    }

    /// What leads from one series to another: lines down to the axis, lines
    /// from the highest to the lowest, and bars from the first series to the
    /// last.
    fn between(
        &mut self,
        g: &Group,
        tops: &[Vec<Option<(f64, f64)>>],
        foot: f64,
        (left, full, cats): (f64, f64, usize),
    ) {
        let each = full / cats as f64;
        if !matches!(g.kind, Kind::Line | Kind::Area) {
            return;
        }
        let count = tops.iter().map(Vec::len).max().unwrap_or(0);
        let at = |i: usize| tops.iter().filter_map(move |t| t.get(i).copied().flatten());
        for (name, to_axis) in [("dropLines", true), ("hiLowLines", false)] {
            let Some(el) = c(g.el, name) else { continue };
            let Some(line) = self.thin(c(el, "spPr")) else {
                continue;
            };
            let mut o = Outline::default();
            for i in 0..count {
                let Some((x, _)) = at(i).next() else { continue };
                let high = at(i).map(|p| p.1).fold(f64::MAX, f64::min);
                let low = at(i).map(|p| p.1).fold(f64::MIN, f64::max);
                let (high, low) = if to_axis {
                    (high.min(foot), low.max(foot))
                } else {
                    (high, low)
                };
                o.0.extend([Step::Move(x, high), Step::Line(x, low)]);
            }
            if !o.0.is_empty() {
                self.page.chart_line(&o, &self.m, &line);
            }
        }
        let Some(el) = c(g.el, "upDownBars") else {
            return;
        };
        let (Some(first), Some(last)) = (tops.first(), tops.last()) else {
            return;
        };
        let gap = num(el, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) / 100.0;
        let wide = each / (1.0 + gap);
        for (a, b) in first.iter().zip(last) {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let up = b.1 <= a.1;
            let props = c(el, if up { "upBars" } else { "downBars" });
            if props.is_none() {
                continue;
            }
            let props = props.and_then(|p| c(p, "spPr"));
            let fill = match props.and_then(fill_of) {
                Some(f) => self.page.look.fill(f, None),
                None => Fill::Solid(self.number.up_down(&self.page.look, up)),
            };
            // Nothing of them lies outside.
            let x = (a.0 - wide / 2.0).max(left);
            let to = (a.0 + wide / 2.0).min(left + full);
            let area = (x, a.1.min(b.1), (to - x).max(0.0), (a.1 - b.1).abs());
            self.rect(area, &fill);
            if let Some(line) = self.thin(props) {
                let o = Outline::rect(area.0, area.1, area.2, area.3);
                self.page.chart_line(&o, &self.m, &line);
            }
        }
    }

    /// The table below a chart.
    fn below(
        &mut self,
        t: &Below,
        groups: &[Group],
        names: &[String],
        (px, py, pw, ph): Area,
        cat_at: &dyn Fn(usize, f64) -> f64,
    ) {
        let series: Vec<(&Group, &Series)> = groups
            .iter()
            .flat_map(|g| g.series.iter().map(move |s| (g, s)))
            .collect();
        let count = names.len();
        let each = pw / count as f64;
        let top = py + ph;
        let shows = |n: &str| on(t.el, n) == Some(true);
        let props = c(t.el, "spPr");
        let own = props.and_then(|p| p.child(ns::A, "ln"));
        let line = match own {
            Some(_) => self.thin(props),
            None => self.number.table(&self.page.look),
        };
        let foot = top + t.row * (series.len() as f64 + 1.0);
        let left = px - t.wide;
        if let Some(line) = line {
            let mut o = Outline::default();
            let mut add = |a: (f64, f64), b: (f64, f64)| {
                o.0.extend([Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
            };
            if shows("showHorzBorder") {
                for i in 1..series.len() {
                    let y = top + t.row * (i as f64 + 1.0);
                    add((left, y), (px + pw, y));
                }
            }
            if shows("showVertBorder") {
                for i in 1..count.min(MAX_TICKS) {
                    let x = px + each * i as f64;
                    add((x, top), (x, foot));
                }
                add((px, top + t.row), (px, foot));
            }
            if shows("showOutline") {
                let y = top + t.row;
                for (a, b) in [
                    ((px, top), (px + pw, top)),
                    ((px + pw, top), (px + pw, foot)),
                    ((px + pw, foot), (left, foot)),
                    ((left, foot), (left, y)),
                    ((left, y), (px + pw, y)),
                    ((px, y), (px, top)),
                ] {
                    add(a, b);
                }
            }
            if !o.0.is_empty() {
                self.page.chart_line(&o, &self.m, &line);
            }
        }
        // Where the columns are narrower than their text, some stay empty.
        let fits = |text: &str| text::width(&t.look, text) <= each * 1.1;
        let shown = count.min(500);
        let middle = |row: usize| top + t.row * (row as f64 + 0.5);
        for (i, name) in names.iter().enumerate().take(shown) {
            let text = wrapped(name, &t.look, each * 0.98)
                .into_iter()
                .next()
                .unwrap_or_default();
            if fits(&text) {
                self.say(&text, px + pw * cat_at(i, 0.0), middle(0), 0.5, &t.look);
            }
        }
        for (k, (g, s)) in series.iter().enumerate() {
            if self.page.canvas.late() {
                return;
            }
            let y = middle(k + 1);
            let size = t.look.size;
            let right = px - size * 0.2;
            let wide = text::width(&t.look, &s.name).min(t.wide);
            if t.keys {
                let x = left + size * 0.3;
                self.key(g, s, (x, y), size * 0.5);
                self.say(&s.name, right - wide, y, 0.0, &t.look);
            } else {
                self.say(&s.name, left + size * 0.2, y, 0.0, &t.look);
            }
            for (i, v) in s.values.iter().enumerate().take(shown) {
                let Some(v) = v else { continue };
                let text = show(*v, &s.code, self.signs);
                if fits(&text) {
                    self.say(&text, px + pw * cat_at(i, 0.0), y, 0.5, &t.look);
                }
            }
        }
    }

    /// The sign of a series beside its name, its left end at `x`.
    fn key(&mut self, g: &Group, s: &Series, (x, y): (f64, f64), size: f64) {
        if matches!(g.kind, Kind::Line | Kind::Scatter) {
            if let Some(mark) = self.marker(g, s, 0) {
                self.dot(&mark, (x + size / 2.0, y));
            } else if let Some(l) =
                self.line_for(c(s.el, "spPr"), Some(self.accent(s.index)), self.wide())
            {
                let o = Outline(vec![Step::Move(x, y), Step::Line(x + size, y)]);
                self.page.chart_line(&o, &self.m, &l);
            }
            return;
        }
        let fill = self.fill_for(s, usize::MAX, false);
        self.rect((x, y - size / 2.0, size, size), &fill);
    }

    /// The name of what an axis divides its values by, if it is shown.
    fn units(&self, axis: &Axis) -> Option<(String, Span)> {
        let units = c(axis.el, "dispUnits")?;
        let label = c(units, "dispUnitsLbl")?;
        if let Some((text, mut look)) = self.title(Some(label), 10.0) {
            look.bold |= c(label, "txPr").is_none();
            return Some((text, look));
        }
        let german = self.german();
        let name = match val(units, "builtInUnit") {
            Some(u) => {
                let (de, en) = match u {
                    "hundreds" => ("Hunderte", "Hundreds"),
                    "thousands" => ("Tausende", "Thousands"),
                    "tenThousands" => ("x 10000", "x 10000"),
                    "hundredThousands" => ("x 100000", "x 100000"),
                    "millions" => ("Millionen", "Millions"),
                    "tenMillions" => ("x 10000000", "x 10000000"),
                    "hundredMillions" => ("x 100000000", "x 100000000"),
                    "billions" => ("Milliarden", "Billions"),
                    "trillions" => ("Billionen", "Trillions"),
                    _ => return None,
                };
                if german { de } else { en }.to_owned()
            }
            None => format!("x {}", show(axis.unit, "General", self.signs)),
        };
        let mut look = self.style(Some(label), 10.0);
        look.bold |= c(label, "txPr").is_none();
        Some((name, look))
    }

    /// Whether a chart is in German; other words are English.
    fn german(&self) -> bool {
        val(self.root, "lang").is_some_and(|l| l.starts_with("de"))
    }

    /// What a trend line is called in the legend.
    fn trend_name(&self, t: &Trend, s: &Series) -> String {
        if let Some(n) = c(t.el, "name") {
            return short(&n.text());
        }
        let german = self.german();
        let kind = match val(t.el, "trendlineType") {
            Some("exp") => "Expon.",
            Some("log") => "Log.",
            Some("poly") => "Poly.",
            Some("power") if german => "Potenz",
            Some("power") => "Power",
            Some("movingAvg") => {
                let n = num(t.el, "period").unwrap_or(2.0).clamp(2.0, 255.0);
                return if german {
                    format!("{n} Periode gleit. Mittelw. ({})", s.name)
                } else {
                    format!("{n} per. Mov. Avg. ({})", s.name)
                };
            }
            _ => "Linear",
        };
        format!("{kind} ({})", s.name)
    }

    fn marker(&self, g: &Group, s: &Series, i: usize) -> Option<Mark> {
        let own = s.own.get(&i).and_then(|p| c(p, "marker"));
        let el = own.or_else(|| c(s.el, "marker"));
        let symbol = el.and_then(|m| val(m, "symbol"));
        let shown = match symbol {
            Some("none") => false,
            Some(_) => true,
            None => match g.kind {
                Kind::Line => on(g.el, "marker") == Some(true),
                Kind::Radar => val(g.el, "radarStyle") != Some("filled"),
                _ => val(g.el, "scatterStyle") != Some("line"),
            },
        };
        if !shown {
            return None;
        }
        let props = el.and_then(|m| c(m, "spPr"));
        let fill = match props.and_then(fill_of) {
            Some(f) => self.page.look.fill(f, None),
            None => Fill::Solid(self.accent(s.index)),
        };
        Some(Mark {
            symbol: symbol
                .filter(|s| *s != "auto")
                .unwrap_or(SYMBOLS[s.index % SYMBOLS.len()])
                .to_owned(),
            size: el
                .and_then(|m| num(m, "size"))
                .unwrap_or(7.0)
                .clamp(2.0, 72.0),
            fill,
            line: self.line_for(props, None, 0.75),
        })
    }

    fn dot(&mut self, mark: &Mark, (x, y): (f64, f64)) {
        let r = mark.size / 2.0;
        let at = self.m.then_inner(Matrix::shift(x - r, y - r));
        let d = mark.size;
        let o = match mark.symbol.as_str() {
            "square" => Outline::rect(0.0, 0.0, d, d),
            "diamond" => Outline::polygon(&[(r, 0.0), (d, r), (r, d), (0.0, r)]),
            "triangle" => Outline::polygon(&[(r, 0.0), (d, d), (0.0, d)]),
            "dash" => Outline::rect(0.0, r * 0.75, d, r * 0.5),
            "dot" => Outline::rect(r, r * 0.75, r, r * 0.5),
            "x" | "star" | "plus" => {
                let mut o = Outline::default();
                let k = if mark.symbol == "plus" {
                    (r, 0.0, 0.0, r)
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };
                if mark.symbol == "plus" {
                    o.0.extend([
                        Step::Move(k.0, 0.0),
                        Step::Line(r, d),
                        Step::Move(0.0, k.3),
                        Step::Line(d, r),
                    ]);
                } else {
                    o.0.extend([
                        Step::Move(0.0, 0.0),
                        Step::Line(d, d),
                        Step::Move(d, 0.0),
                        Step::Line(0.0, d),
                    ]);
                    if mark.symbol == "star" {
                        o.0.extend([Step::Move(r, 0.0), Step::Line(r, d)]);
                    }
                }
                if let Some(l) = mark.line.clone().or(match &mark.fill {
                    Fill::Solid(_) => Some(Line {
                        fill: mark.fill.clone(),
                        pen: Pen {
                            width: 0.75,
                            dash: Vec::new(),
                            cap: Cap::Butt,
                            join: Join::Miter,
                            ..Pen::default()
                        },
                        head: None,
                        tail: None,
                    }),
                    _ => None,
                }) {
                    self.page.chart_line(&o, &at, &l);
                }
                return;
            }
            _ => Outline::ellipse(0.0, 0.0, d, d),
        };
        self.page.chart_fill(&o, &at, &mark.fill, d, d);
        if let Some(l) = &mark.line {
            self.page.chart_line(&o, &at, l);
        }
    }
}

/// The largest size of the bubbles of a group.
fn biggest(g: &Group) -> f64 {
    let sizes = g.series.iter().flat_map(|s| s.sizes.iter().flatten());
    sizes.fold(0.0_f64, |a, b| a.max(b.abs())).max(1.0e-300)
}

/// How large the largest bubble is against the room beside it.
fn bubble_scale(g: &Group) -> f64 {
    let scale = num(g.el, "bubbleScale").unwrap_or(100.0);
    0.2965 * scale.clamp(0.0, 300.0) / 100.0
}

/// The radius of a bubble in a chart whose shorter side is this long. The
/// greatest one takes a share of the room that is left beside it, so it never
/// gets larger than the chart however large the scale is.
fn bubble(g: &Group, s: &Series, i: usize, biggest: f64, side: f64) -> f64 {
    let size = s.sizes.get(i).copied().flatten().unwrap_or(1.0).abs();
    let part = if val(g.el, "sizeRepresents") == Some("w") {
        size / biggest
    } else {
        (size / biggest).sqrt()
    };
    let share = bubble_scale(g);
    (side - 8.0).max(0.0) / 2.0 * share / (1.0 + share) * part.min(1.0)
}

/// What is needed to draw the error bars of a series.
struct Reaches<'s, 'e> {
    bars: &'s ErrorBars<'e>,
    reach: Vec<(f64, f64)>,
    values: Vec<Option<f64>>,
    tops: Vec<Option<(f64, f64)>>,
    lying: bool,
}

/// The table below a chart.
struct Below<'e> {
    el: &'e Element,
    look: Span,
    keys: bool,
    /// How wide the names of the series are, and how high a row is.
    wide: f64,
    row: f64,
}

/// The sign at a point of a line.
struct Mark {
    symbol: String,
    size: f64,
    fill: Fill,
    line: Option<Line>,
}

/// What an axis divides its values by: "in thousands" and the like.
fn unit(axis: &Element) -> f64 {
    let Some(units) = c(axis, "dispUnits") else {
        return 1.0;
    };
    let built_in = val(units, "builtInUnit").map(|u| match u {
        "hundreds" => 1.0e2,
        "thousands" => 1.0e3,
        "tenThousands" => 1.0e4,
        "hundredThousands" => 1.0e5,
        "millions" => 1.0e6,
        "tenMillions" => 1.0e7,
        "hundredMillions" => 1.0e8,
        "billions" => 1.0e9,
        "trillions" => 1.0e12,
        _ => 1.0,
    });
    built_in
        .or_else(|| num(units, "custUnit"))
        .filter(|u| *u > 0.0)
        .unwrap_or(1.0)
}

/// The side the labels of an axis stand on: 0 left, 1 above, 2 right,
/// 3 below. PowerPoint does not look at `axPos` for more than whether the
/// axis lies; the side follows from where it crosses the other axis and
/// from which way that one runs.
fn side_of(axis: &Axis, all: &[Axis]) -> usize {
    let said = match val(axis.el, "axPos") {
        Some("l") => 0,
        Some("t") => 1,
        Some("r") => 2,
        _ => 3,
    };
    let Some(other) = all
        .iter()
        .find(|a| val(axis.el, "crossAx").is_some_and(|id| id == a.id))
    else {
        return said;
    };
    let high = match val(axis.el, "tickLblPos") {
        Some("low") => false,
        Some("high") => true,
        _ => val(axis.el, "crosses") == Some("max"),
    };
    match (said % 2 == 1, high != other.reversed) {
        (true, true) => 1,
        (true, false) => 3,
        (false, true) => 2,
        (false, false) => 0,
    }
}

fn axes(plot: &Element) -> Vec<Axis<'_>> {
    plot.elements()
        .filter(|e| matches!(e.local(), "catAx" | "valAx" | "dateAx" | "serAx"))
        .take(16)
        .map(|el| Axis {
            el,
            id: val(el, "axId").unwrap_or_default().to_owned(),
            values: el.local() == "valAx",
            low: 0.0,
            high: 1.0,
            step: 1.0,
            log: None,
            reversed: c(el, "scaling").and_then(|s| val(s, "orientation")) == Some("maxMin"),
            shown: on(el, "delete") != Some(true),
            unit: unit(el),
        })
        .collect()
}

/// A line through points; where one is missing it is interrupted.
fn curve(points: &[Option<(f64, f64)>], smooth: bool, spans: bool) -> Outline {
    let mut runs: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
    for p in points {
        match (p, runs.last_mut()) {
            (Some(p), Some(run)) => run.push(*p),
            (None, _) if !spans => runs.push(Vec::new()),
            _ => {}
        }
    }
    let mut o = Outline::default();
    for run in runs.iter().filter(|r| r.len() > 1) {
        o.0.push(Step::Move(run[0].0, run[0].1));
        for i in 1..run.len() {
            let (a, b) = (run[i - 1], run[i]);
            if !smooth {
                o.0.push(Step::Line(b.0, b.1));
                continue;
            }
            let before = run[i.saturating_sub(2)];
            let after = run[(i + 1).min(run.len() - 1)];
            o.0.push(Step::Cubic(
                a.0 + (b.0 - before.0) / 6.0,
                a.1 + (b.1 - before.1) / 6.0,
                b.0 - (after.0 - a.0) / 6.0,
                b.1 - (after.1 - a.1) / 6.0,
                b.0,
                b.1,
            ));
        }
    }
    o
}

fn longest_word(text: &str, look: &Span) -> f64 {
    text.split_whitespace()
        .map(|w| text::width(look, w))
        .fold(0.0, f64::max)
}

/// A label in lines of at most this width.
fn wrapped(text: &str, look: &Span, width: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace().take(100) {
        match out.last_mut() {
            Some(line) if text::width(look, &format!("{line} {word}")) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_owned()),
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(el: &Element) -> Axis<'_> {
        Axis {
            el,
            id: String::new(),
            values: true,
            low: 0.0,
            high: 0.0,
            step: 0.0,
            log: None,
            reversed: false,
            shown: true,
            unit: 1.0,
        }
    }

    #[test]
    fn axes_end_at_round_numbers() {
        let el = Element::new("c:valAx", ns::C);
        let mut a = axis(&el);
        a.settle(9.8, 13.1, 8.0, 0.05);
        assert_eq!((a.low, a.high, a.step), (0.0, 14.0, 2.0));
        a.settle(-4.0, 11.0, 8.0, 0.05);
        assert!(a.low <= -4.0 && a.high >= 11.0);
        a.settle(0.0, 0.0, 8.0, 0.05);
        assert!(a.high > a.low);
        for (lo, hi) in [(f64::NAN, 1.0), (1.0e99, 1.0e99), (-1.0e-99, 1.0e-99)] {
            a.settle(lo, hi, 8.0, 0.05);
            assert!(a.high > a.low && a.ticks().len() <= MAX_TICKS);
        }
    }

    #[test]
    fn lines_are_interrupted_where_points_are_missing() {
        let p = [
            Some((0.0, 0.0)),
            Some((1.0, 1.0)),
            None,
            Some((3.0, 0.0)),
            Some((4.0, 0.0)),
        ];
        let moves = |o: Outline| o.0.iter().filter(|s| matches!(s, Step::Move(..))).count();
        assert_eq!(moves(curve(&p, false, false)), 2);
        assert_eq!(moves(curve(&p, true, true)), 1);
    }
}
