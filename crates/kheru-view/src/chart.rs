//! Charts, drawn from the values the file holds beside them.

use std::collections::HashMap;

use kheru_ooxml::{Element, ns};
use zeno::{Cap, Join};

use crate::canvas::{Matrix, Outline, Pen, Rgba, Step};
use crate::number::{Signs, show};
use crate::slide::Page;
use crate::style::{Fill, Line, fill_of, number};
use crate::text::{self, Span};

/// The most series and points that are drawn.
const MAX_SERIES: usize = 256;
const MAX_POINTS: usize = 10_000;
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
    labels: Vec<String>,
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
}

/// Lines that reach from the points of a series.
struct ErrorBars<'e> {
    el: &'e Element,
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
        let Some(i) = number(p, "idx").filter(|i| (0.0..most as f64).contains(i)) else {
            continue;
        };
        let i = i as usize;
        if out.len() <= i {
            out.resize(i + 1, None);
        }
        out[i] = c(p, "v").map(|v| short(&v.text()));
    }
    *room -= out.len();
    (out, code)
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
    room: &mut usize,
) -> Series<'e> {
    let cats = c(el, "cat").or_else(|| c(el, "xVal"));
    let (values, code) = points(c(el, "val").or_else(|| c(el, "yVal")), room);
    let (labels, label_code) = points(cats, room);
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
    let xs = numbers(&labels);
    let values = numbers(&values);
    // One across and one along is all there is.
    let bars = el.children_named(ns::C, "errBars").take(2);
    let bars = bars.filter_map(|b| error_bars(b, &values, room)).collect();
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
        xs,
        values,
        sizes: numbers(&points(c(el, "bubbleSize"), room).0),
        code: code.unwrap_or_default(),
        own: by_index(Some(el), "dPt"),
        marks: by_index(labelled, "dLbl"),
        labelled,
        bars,
    }
}

/// The error bars of a series. Nothing for those that come from statistics
/// PowerPoint works out.
fn error_bars<'e>(
    el: &'e Element,
    values: &[Option<f64>],
    room: &mut usize,
) -> Option<ErrorBars<'e>> {
    let fixed = num(el, "val").unwrap_or(0.0);
    let mut own = |name: &str| numbers(&points(c(el, name), room).0);
    let (plus, minus) = (own("plus"), own("minus"));
    let kind = val(el, "errValType").unwrap_or("fixedVal");
    if !matches!(kind, "cust" | "fixedVal" | "percentage") {
        return None;
    }
    let which = val(el, "errBarType").unwrap_or("both");
    let long = |i: usize, v: f64, own: &[Option<f64>], other: &str| {
        if which == other {
            return 0.0;
        }
        match kind {
            "cust" => own.get(i).copied().flatten().unwrap_or(0.0),
            "percentage" => v.abs() * fixed / 100.0,
            _ => fixed,
        }
    };
    *room = room.saturating_sub(values.len());
    let reach = values.iter().enumerate().map(|(i, v)| {
        let v = v.unwrap_or(0.0);
        (long(i, v, &minus, "plus"), long(i, v, &plus, "minus"))
    });
    Some(ErrorBars {
        el,
        reach: reach.collect(),
    })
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
    for (name, what) in [
        ("dTable", "the table below a chart is not drawn"),
        (
            "dropLines",
            "lines between the points of a chart and its axis are not drawn",
        ),
        (
            "hiLowLines",
            "lines between the series of a chart are not drawn",
        ),
        (
            "upDownBars",
            "bars between the series of a chart are not drawn",
        ),
    ] {
        let there = |e: &Element| c(e, name).is_some();
        if there(plot) || plot.elements().any(there) {
            page.look.note(what);
        }
    }
    for el in plot.elements() {
        let name = el.local();
        if !name.ends_with("Chart") {
            continue;
        }
        let kind = match name {
            "barChart" | "bar3DChart" => Kind::Bar,
            "lineChart" | "line3DChart" => Kind::Line,
            "areaChart" | "area3DChart" => Kind::Area,
            "pieChart" | "pie3DChart" | "doughnutChart" => Kind::Pie,
            "scatterChart" => Kind::Scatter,
            "bubbleChart" => Kind::Bubble,
            "radarChart" => Kind::Radar,
            _ => return page.missing(m, w, h, "a chart of a rare kind"),
        };
        if name.contains("3D") {
            page.look.note("charts in three dimensions are drawn flat");
        }
        let series: Vec<Series> = el
            .children_named(ns::C, "ser")
            .take(left)
            .map(|s| read_series(s, el, signs, &mut room))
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
    };
    d.frame(c(root, "spPr"), (0.0, 0.0, w, h));
    d.all(chart, plot, &groups);
}

impl<'e> Drawing<'_, '_, '_, 'e> {
    /// The text style of an element with `c:txPr`.
    fn style(&self, el: Option<&Element>, size: f64) -> Span {
        let own = el.and_then(|e| c(e, "txPr"));
        let props: Vec<&Element> = own.into_iter().chain(c(self.root, "txPr")).collect();
        self.page.chart_text(&props, size)
    }

    fn rect(&mut self, (x, y, w, h): Area, fill: &Fill) {
        let m = self.m.then_inner(Matrix::shift(x, y));
        self.page
            .chart_fill(&Outline::rect(0.0, 0.0, w, h), &m, fill, w, h, "");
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
        let whole = text::draw_span(&mut self.page.canvas, &self.m, look, text, at, 0.0);
        self.page.tell_missing(whole);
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

    /// The colour a series has when nothing is said.
    fn accent(&self, i: usize) -> Rgba {
        let [r, g, b] = self
            .page
            .look
            .slot(&format!("accent{}", i % 6 + 1))
            .unwrap_or([90, 90, 90]);
        // From the seventh on the colours come again, darker.
        let by = [1.0, 0.6, 0.8, 0.5][i / 6 % 4];
        let f = |v: u8| (f64::from(v) * by) as u8;
        [f(r), f(g), f(b), 255]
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
            None => Fill::Solid(self.accent(if vary { i } else { s.index })),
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

    fn all(&mut self, chart: &Element, plot: &'e Element, groups: &[Group]) {
        let pad = 5.0_f64.min(self.w * 0.02).min(self.h * 0.02);
        let mut area = (pad, pad, self.w - 2.0 * pad, self.h - 2.0 * pad);
        let removed = on(chart, "autoTitleDeleted") == Some(true);
        let title = self.title(c(chart, "title"), 14.0);
        // A chart of one series is named after it.
        let title = title.or_else(|| {
            let only = groups.iter().flat_map(|g| &g.series).collect::<Vec<_>>();
            (c(chart, "title").is_some() && !removed && only.len() == 1)
                .then(|| (only[0].name.clone(), self.style(c(chart, "title"), 14.0)))
        });
        if let Some((text, look)) = title {
            let tall = look.size * 1.25;
            self.say(&text, self.w / 2.0, area.1 + tall / 2.0 + 2.0, 0.5, &look);
            let used = tall + 10.0;
            area.1 += used;
            area.3 -= used;
        }
        if let Some(legend) = c(chart, "legend") {
            area = self.legend(legend, groups, area);
        }
        if area.2 < 10.0 || area.3 < 10.0 {
            return;
        }
        let Some(first) = groups.first() else { return };
        match first.kind {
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
    fn legend(&mut self, el: &Element, groups: &[Group], area: Area) -> Area {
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
        }
        let mut entries = Vec::new();
        for g in groups {
            let vary = g.kind == Kind::Pie && on(g.el, "varyColors") != Some(false);
            if vary {
                if let Some(s) = g.series.first() {
                    // Only the first entries find a place.
                    for i in 0..s.values.len().max(s.labels.len()).min(1000) {
                        entries.push(Entry {
                            text: s.labels.get(i).cloned().unwrap_or_default(),
                            fill: self.fill_for(s, i, true),
                            line: None,
                            dot: false,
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
                        self.marker(g, s, 0).map_or(Fill::None, |m| m.fill),
                        self.line_for(c(s.el, "spPr"), usual, 2.25),
                    )
                } else {
                    (self.fill_for(s, usize::MAX, false), None)
                };
                entries.push(Entry {
                    text: s.name.clone(),
                    fill,
                    line,
                    dot: lined,
                });
            }
        }
        // Trend lines come after all series.
        for s in groups.iter().flat_map(|g| &g.series) {
            if let Some(t) = c(s.el, "trendline") {
                entries.push(Entry {
                    text: c(t, "name")
                        .map_or_else(|| format!("Linear ({})", s.name), |n| short(&n.text())),
                    fill: Fill::None,
                    line: self.line_for(c(t, "spPr"), Some(self.accent(s.index)), 1.5),
                    dot: true,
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
        let keys = |e: &Entry| size * if e.dot { 2.2 } else { 0.7 };
        let gap = size * 0.4;
        let tall = size * 1.5;
        let widths: Vec<f64> = entries
            .iter()
            .map(|e| keys(e) + gap + text::width(&look, &e.text))
            .collect();
        let (x, y, w, h) = area;
        let side = val(el, "legendPos").unwrap_or("r");
        let over = on(el, "overlay") == Some(true);
        let mut places = Vec::new();
        let rest = if matches!(side, "t" | "b") {
            // Rows, each in the middle.
            let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
            let mut used = 0.0;
            for (i, wide) in widths.iter().enumerate() {
                if used + wide > w
                    && let Some(last) = rows.last()
                    && !last.is_empty()
                {
                    rows.push(Vec::new());
                    used = 0.0;
                }
                used += wide + size * 1.4;
                if let Some(last) = rows.last_mut() {
                    last.push(i);
                }
            }
            let all = tall * rows.len() as f64;
            let top = if side == "t" { y } else { y + h - all };
            for (r, row) in rows.iter().enumerate() {
                let wide: f64 = row.iter().map(|i| widths[*i]).sum::<f64>()
                    + size * 1.4 * (row.len() as f64 - 1.0);
                let mut at = x + (w - wide) / 2.0;
                for i in row {
                    places.push((*i, at, top + tall * (r as f64 + 0.5)));
                    at += widths[*i] + size * 1.4;
                }
            }
            let used = all + size * 0.5;
            if side == "t" {
                (x, y + used, w, h - used)
            } else {
                (x, y, w, h - used)
            }
        } else {
            let wide = widths.iter().copied().fold(0.0, f64::max).min(w * 0.45);
            let all = tall * entries.len() as f64;
            let top = if side == "tr" {
                y
            } else {
                y + (h - all).max(0.0) / 2.0
            };
            let left = if side == "l" { x } else { x + w - wide };
            for i in 0..entries.len() {
                places.push((i, left, top + tall * (i as f64 + 0.5)));
            }
            let used = wide + size;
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
                if e.fill != Fill::None {
                    let r = size * 0.28;
                    let o = Outline::ellipse(x + key / 2.0 - r, y - r, 2.0 * r, 2.0 * r);
                    self.page.chart_fill(&o, &self.m, &e.fill, r, r, "");
                }
            } else {
                let fill = e.fill.clone();
                self.rect((x, y - key / 2.0, key, key), &fill);
            }
            self.say(&e.text, x + key + gap, y, 0.0, &look);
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
            (0..s.values.len().min(50)).any(|i| {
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
        let full = w.min(h) / 2.0 * if outside { 0.8 } else { 1.0 } / (1.0 + most);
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
            self.page.begin_marks(c(s.el, "spPr"));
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
                    .chart_fill(&o, &self.m, &fill, 2.0 * full, 2.0 * full, "");
                if let Some(l) = self.line_for(Self::point_props(s, i), None, 0.75) {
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
                        full + look.size * 0.3 + tall / 2.0 * mid.to_radians().sin().abs()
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
            self.page.end_marks(c(s.el, "spPr"), &self.m);
            for (text, p, side, look) in labels {
                self.say_lines(&text, p.0, p.1, side, &look);
            }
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
        let r = (w.min(h) / 2.0 - look.size * 1.8).max(5.0);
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
        let grid = c(axis.el, "majorGridlines")
            .and_then(|g| self.line_for(c(g, "spPr"), Some([200, 200, 200, 255]), 0.75));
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
                let p = spot(i, 1.0 + look.size * 0.9 / r);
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
                self.page.begin_marks(c(s.el, "spPr"));
                if filled {
                    let fill = self.fill_for(s, usize::MAX, false);
                    self.page.chart_fill(&o, &self.m, &fill, w, h, "");
                }
                let usual = (!filled).then(|| self.accent(s.index));
                if let Some(l) = self.line_for(c(s.el, "spPr"), usual, 2.25) {
                    self.page.chart_line(&o, &self.m, &l);
                }
                self.page.end_marks(c(s.el, "spPr"), &self.m);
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
                self.say(&text, p.0 - 3.0, p.1, 1.0, &look);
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
        let mut widen = |i: Option<usize>, v: f64| {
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
                        if v > 0.0 { up += v } else { down += v }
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
                for (v, (down, up)) in s.bars.iter().flat_map(|b| s.values.iter().zip(&b.reach)) {
                    if let Some(v) = v {
                        widen(yi, v - down);
                        widen(yi, v + up);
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
        for (i, axis) in all.iter_mut().enumerate() {
            if !axis.values {
                continue;
            }
            let (lo, hi) = ranges[i].unwrap_or((0.0, 1.0));
            let size = self.page.chart_text(
                &c(axis.el, "txPr").into_iter().collect::<Vec<_>>(),
                look.size,
            );
            let room = if lies(axis) {
                w / (size.size * 4.5)
            } else {
                h / (size.size * 1.9)
            };
            axis.settle(lo, hi, room.clamp(2.0, 10.0), 0.05);
        }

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

        // Room for the labels and titles of the axes.
        let mut sides = [0.0_f64; 4]; // left, top, right, bottom
        let mut words = [0.0_f64; 4]; // the same without titles
        struct Side {
            axis: usize,
            side: usize,
            look: Span,
            title: Option<(String, Span)>,
            labels: f64,
            /// How the title is turned and how deep it is then.
            turn: f64,
            deep: f64,
        }
        let mut drawn: Vec<Side> = Vec::new();
        for (i, axis) in all.iter().enumerate() {
            if !axis.shown {
                continue;
            }
            let side = side_of(axis, &all);
            let look = self.style(Some(axis.el), 10.0);
            let hidden = val(axis.el, "tickLblPos") == Some("none");
            let labels = if hidden {
                0.0
            } else if side % 2 == 1 {
                let lines = if axis.values {
                    1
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
                look.size * 1.2 * lines as f64 + look.size * 0.6
            } else {
                let widest = if axis.values {
                    axis.ticks()
                        .iter()
                        .map(|v| text::width(&look, &show(*v / axis.unit, &code[i], self.signs)))
                        .fold(0.0, f64::max)
                } else {
                    names
                        .iter()
                        .take(500)
                        .map(|n| text::width(&look, n))
                        .fold(0.0, f64::max)
                };
                widest.min(w * 0.4) + look.size * 0.6
            };
            let title = self.title(c(axis.el, "title"), 10.0);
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
            if c(axis.el, "dispUnits").is_some_and(|u| c(u, "dispUnitsLbl").is_some()) {
                self.page
                    .look
                    .note("the name of the units of an axis is not drawn");
            }
            let deep = title.as_ref().map_or(0.0, |(text, look)| {
                if side.is_multiple_of(2) && turn.abs() < 1.0 {
                    (text::width(look, text) + look.size * 0.6).min(w * 0.4)
                } else {
                    look.size * 1.6
                }
            });
            let own = labels + deep;
            sides[side] = sides[side].max(own);
            words[side] = words[side].max(labels);
            drawn.push(Side {
                axis: i,
                side,
                look,
                title,
                labels,
                turn,
                deep,
            });
        }
        // The first label reaches over the end of its axis.
        let over = look.size * 0.6;
        let of = |l: &Element, n: &str, usual: f64| {
            num(l, n)
                .filter(|v| v.is_finite())
                .unwrap_or(usual)
                .clamp(0.0, 1.0)
        };
        let plot_area = match (inner, outer) {
            (None, Some(l)) => {
                let (x, y) = (of(l, "x", 0.0) * self.w, of(l, "y", 0.0) * self.h);
                let (w, h) = (of(l, "w", 1.0) * self.w, of(l, "h", 1.0) * self.h);
                (
                    x + words[0].max(over),
                    y + words[1].max(over),
                    (w - words[0].max(over) - words[2]).max(1.0),
                    (h - words[1].max(over) - words[3].max(over)).max(1.0),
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
                y + sides[1].max(over),
                (w - sides[0].max(over) - sides[2].max(over)).max(1.0),
                (h - sides[1].max(over) - sides[3].max(over)).max(1.0),
            ),
        };
        let (px, py, pw, ph) = plot_area;
        self.frame(c(plot, "spPr"), plot_area);

        // Where a category begins, as a share of its axis. Lines and areas
        // alone may reach from edge to edge.
        let edge = all
            .iter()
            .any(|a| a.values && val(a.el, "crossBetween") == Some("midCat"))
            && !groups.iter().any(|g| g.kind == Kind::Bar);
        let turned = all.iter().find(|a| !a.values).is_some_and(|a| a.reversed);
        let cat_at = |i: usize, shift: f64| {
            let t = if edge && cats > 1 {
                i as f64 / (cats as f64 - 1.0)
            } else {
                (i as f64 + 0.5 + shift) / cats as f64
            };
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
            let gray = if minor { 242 } else { 217 };
            let Some(line) = self.line_for(c(g, "spPr"), Some([gray, gray, gray, 255]), 0.75)
            else {
                continue;
            };
            let at: Vec<f64> = if minor {
                if !axis.values || axis.log.is_some() {
                    self.page
                        .look
                        .note("some fine lines of the grid of a chart are not drawn");
                    continue;
                }
                let mut fine = axis.clone();
                fine.step = num(axis.el, "minorUnit")
                    .filter(|s| *s > 0.0 && *s < axis.step)
                    .unwrap_or(axis.step / 5.0);
                fine.ticks().iter().map(|v| axis.at(*v)).collect()
            } else if axis.values {
                axis.ticks().iter().map(|v| axis.at(*v)).collect()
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
            let biggest = g
                .series
                .iter()
                .flat_map(|s| s.sizes.iter().flatten())
                .fold(0.0_f64, |a, b| a.max(b.abs()));
            let scale = num(g.el, "bubbleScale").unwrap_or(100.0).clamp(0.0, 300.0) / 100.0;
            for (n, s) in g.series.iter().enumerate() {
                if self.page.canvas.late() {
                    return;
                }
                self.page.begin_marks(c(s.el, "spPr"));
                // The points of the series on the slide, and what is below.
                let mut tops: Vec<Option<(f64, f64)>> = Vec::new();
                let mut feet: Vec<(f64, f64)> = Vec::new();
                let total = if points_(g) { s.values.len() } else { cats };
                for i in 0..total {
                    if self.page.canvas.late() {
                        return;
                    }
                    let value = s.values.get(i).copied().flatten();
                    let Some(value) = value.or((g.kind == Kind::Area).then_some(0.0)) else {
                        tops.push(None);
                        feet.push((0.0, 0.0));
                        continue;
                    };
                    if points_(g) {
                        let Some(xa) = &x_axis else { break };
                        // Without numbers the points are counted.
                        let v = s.xs.get(i).copied().flatten().unwrap_or(i as f64 + 1.0);
                        let p = (px + pw * xa.at(v), py + ph * (1.0 - axis.at(value)));
                        tops.push(Some(p));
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
                        let t = thick * ph / cats as f64;
                        let y = py + ph * (1.0 - mid) - t / 2.0;
                        (px + pw * a.min(b), y, pw * (a - b).abs(), t)
                    } else {
                        let t = thick * pw / cats as f64;
                        let x = px + pw * mid - t / 2.0;
                        (x, py + ph * (1.0 - a.max(b)), t, ph * (a - b).abs())
                    };
                    let fill = self.fill_for(s, i, vary);
                    self.rect(rect, &fill);
                    if let Some(l) = self.line_for(Self::point_props(s, i), None, 0.75) {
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
                match g.kind {
                    Kind::Area => {
                        let mut ring: Vec<(f64, f64)> = tops.iter().flatten().copied().collect();
                        ring.extend(feet.iter().rev());
                        let o = Outline::polygon(&ring);
                        let fill = self.fill_for(s, usize::MAX, false);
                        let at = self.m.then_inner(Matrix::shift(px, py));
                        let back = Matrix::shift(-px, -py);
                        let moved = o.moved(&back);
                        self.page.chart_fill(&moved, &at, &fill, pw, ph, "");
                        if let Some(l) = self.line_for(c(s.el, "spPr"), None, 0.75) {
                            self.page.chart_line(&o, &self.m, &l);
                        }
                    }
                    Kind::Line | Kind::Scatter => {
                        let bare = val(g.el, "scatterStyle") == Some("marker");
                        let usual = (!bare).then(|| self.accent(s.index));
                        let spans = val(self.root_chart(), "dispBlanksAs") == Some("span");
                        if let Some(l) = self.line_for(c(s.el, "spPr"), usual, 2.25) {
                            let o = curve(&tops, on(s.el, "smooth") == Some(true), spans);
                            self.page.chart_line(&o, &self.m, &l);
                        }
                    }
                    Kind::Bubble => {
                        let full = pw.min(ph) * 0.125 * scale;
                        for (i, p) in tops.iter().enumerate() {
                            let size = s.sizes.get(i).copied().flatten().unwrap_or(1.0).abs();
                            let part = if val(g.el, "sizeRepresents") == Some("w") {
                                size / biggest.max(1.0e-300)
                            } else {
                                (size / biggest.max(1.0e-300)).sqrt()
                            };
                            let r = full * part.min(1.0);
                            let Some((x, y)) = p else { continue };
                            let o = Outline::ellipse(0.0, 0.0, 2.0 * r, 2.0 * r);
                            let at = self.m.then_inner(Matrix::shift(x - r, y - r));
                            let fill = self.fill_for(s, i, vary);
                            self.page.chart_fill(&o, &at, &fill, 2.0 * r, 2.0 * r, "");
                            if let Some(l) = self.line_for(Self::point_props(s, i), None, 0.75) {
                                self.page.chart_line(&o, &at, &l);
                            }
                        }
                    }
                    _ => {}
                }
                self.page.end_marks(c(s.el, "spPr"), &self.m);
                if let Some(t) = c(s.el, "trendline") {
                    self.trend(t, s, &tops, plot_area);
                }
                if s.bars.len() < s.el.children_named(ns::C, "errBars").count() {
                    self.page
                        .look
                        .note("error bars by the spread of the values are not drawn");
                }
                for bars in &s.bars {
                    if flat || points_(g) || stacked {
                        self.page
                            .look
                            .note("error bars are only drawn on points and bars that stand");
                        continue;
                    }
                    let up = |v: f64| py + ph * (1.0 - axis.at(v).clamp(0.0, 1.0));
                    self.error_bars(bars, s, &tops, &up);
                }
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
            if let Some(line) = self.line_for(c(axis.el, "spPr"), Some([191, 191, 191, 255]), 0.75)
            {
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
            if d.labels > 0.0 {
                if axis.values {
                    for v in axis.ticks() {
                        let text = show(v / axis.unit, &code[d.axis], self.signs);
                        let t = axis.at(v);
                        let (x, y, side) = match d.side {
                            0 => (base - gap, py + ph * (1.0 - t), 1.0),
                            2 => (base + gap, py + ph * (1.0 - t), 0.0),
                            1 => (px + pw * t, base - gap - d.look.size * 0.5, 0.5),
                            _ => (px + pw * t, base + gap + d.look.size * 0.5, 0.5),
                        };
                        self.say(&text, x, y, side, &d.look);
                    }
                } else {
                    let long = if lies { pw } else { ph };
                    let each = long / cats as f64;
                    // Where labels would touch, only every second or third.
                    let need = if lies {
                        names
                            .iter()
                            .take(500)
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
                                    (base - gap, 1.0)
                                } else {
                                    (base + gap, 0.0)
                                };
                                let lines = wrapped(&names[i], &d.look, d.labels);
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
            if let Some((text, look)) = &d.title {
                let far = d.labels + d.deep / 2.0;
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

    /// A straight line through the points, as they lie.
    fn trend(&mut self, t: &Element, s: &Series, tops: &[Option<(f64, f64)>], area: Area) {
        if val(t, "trendlineType") != Some("linear") {
            self.page
                .look
                .note("trend lines that are curved are not drawn");
            return;
        }
        let p: Vec<(f64, f64)> = tops.iter().flatten().copied().collect();
        let n = p.len() as f64;
        if n < 2.0 {
            return;
        }
        let (mx, my) = (
            p.iter().map(|p| p.0).sum::<f64>() / n,
            p.iter().map(|p| p.1).sum::<f64>() / n,
        );
        let var: f64 = p.iter().map(|p| (p.0 - mx).powi(2)).sum();
        if var <= 0.0 {
            return;
        }
        let k = p.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / var;
        let ends = p
            .iter()
            .map(|p| p.0)
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let y = |x: f64| (my + k * (x - mx)).max(area.1).min(area.1 + area.3);
        let o = Outline(vec![
            Step::Move(ends.0, y(ends.0)),
            Step::Line(ends.1, y(ends.1)),
        ]);
        if let Some(l) = self.line_for(c(t, "spPr"), Some(self.accent(s.index)), 1.5) {
            self.page.chart_line(&o, &self.m, &l);
        }
    }

    /// Lines with caps that reach up and down from the points.
    fn error_bars(
        &mut self,
        bars: &ErrorBars,
        s: &Series,
        tops: &[Option<(f64, f64)>],
        up: &dyn Fn(f64) -> f64,
    ) {
        let Some(line) = self.line_for(c(bars.el, "spPr"), Some([89, 89, 89, 255]), 0.75) else {
            return;
        };
        let bare = on(bars.el, "noEndCap") == Some(true);
        let cap = if bare { 0.0 } else { 3.0 };
        let mut o = Outline::default();
        for ((p, v), (down, above)) in tops.iter().zip(&s.values).zip(&bars.reach) {
            let (Some((x, _)), Some(v)) = (p, v) else {
                continue;
            };
            for long in [-down, *above] {
                if long == 0.0 {
                    continue;
                }
                let end = up(v + long);
                o.0.extend([
                    Step::Move(*x, up(*v)),
                    Step::Line(*x, end),
                    Step::Move(x - cap, end),
                    Step::Line(x + cap, end),
                ]);
            }
        }
        if !o.0.is_empty() {
            self.page.chart_line(&o, &self.m, &line);
        }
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
                Kind::Radar => val(g.el, "radarStyle") == Some("marker"),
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
            symbol: symbol.unwrap_or("circle").to_owned(),
            size: el
                .and_then(|m| num(m, "size"))
                .unwrap_or(5.0)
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
                }
                if let Some(l) = mark.line.clone().or(match &mark.fill {
                    Fill::Solid(_) => Some(Line {
                        fill: mark.fill.clone(),
                        pen: Pen {
                            width: 1.0,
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
        self.page.chart_fill(&o, &at, &mark.fill, d, d, "");
        if let Some(l) = &mark.line {
            self.page.chart_line(&o, &at, l);
        }
    }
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
