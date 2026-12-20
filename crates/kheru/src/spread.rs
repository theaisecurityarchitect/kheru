//! Histograms and box plots: how values spread.
//!
//! As with waterfalls, PowerPoint has kinds of its own for them that only its
//! newer versions draw. Here a histogram is a chart with columns whose heights
//! the workbook counts from the values, and a box plot is made of stacked bars
//! with error bars, so every program shows them.

use kheru_ooxml::chart::{self as c, Chart, ErrorBars, Plot, PlotKind, Series, SourceColumn};
use kheru_ooxml::color::Color;
use kheru_ooxml::workbook::CellValue;

use crate::bridge::{made, name_of, usual_format};
use crate::layout::Builder;
use crate::model::{
    AxisChoice, AxisSpec, ChartEl, ChartKind, LabelSpec, Labels, LegendPos, SeriesSpec, Stacking,
};
use crate::scene::{Ph, Rect, Shape, ShapeKind};
use crate::values::Paint;

/// The most ranges somebody may ask for, and the most that are made unasked.
const MAX_BINS: usize = 100;
const USUAL_BINS: f64 = 30.0;

/// The most values beyond the whiskers that are drawn for one category.
const MAX_OUTLIERS: usize = 12;

/// Fewer values than this say little as a box.
const FEW: usize = 5;

/// The most categories the description of a box plot goes through.
const TOLD: usize = 6;

/// Nothing larger than this is drawn.
const LARGEST: f64 = 1e100;

/// The number a step of an axis should have: without the dust that
/// calculating leaves behind.
fn clean(v: f64) -> f64 {
    format!("{v:.11e}").parse().unwrap_or(v)
}

/// The smallest step of this list, times a power of ten, that is at least
/// `raw`.
fn nice(raw: f64, steps: &[f64]) -> f64 {
    let power = 10f64.powi(raw.log10().floor() as i32);
    for s in steps {
        if s * power >= raw * (1.0 - 1e-9) {
            return clean(s * power);
        }
    }
    clean(10.0 * power)
}

/// A value at a share of the sorted ones, counted as `QUARTILE.EXC` of Excel
/// does. With very few values it is the first or the last.
fn quantile(sorted: &[f64], share: f64) -> f64 {
    let Some(last) = sorted.len().checked_sub(1) else {
        return 0.0;
    };
    let at = (share * (last as f64 + 2.0) - 1.0).clamp(0.0, last as f64);
    let i = at.floor() as usize;
    let (a, b) = (sorted[i], sorted[(i + 1).min(last)]);
    a + (b - a) * at.fract()
}

/// The ranges of a histogram.
struct Bins {
    /// Where each begins, and at the end where the last one ends.
    edges: Vec<f64>,
    /// Whether all values are whole numbers and the ranges as well. Then a
    /// range is named by the first and the last number in it.
    whole: bool,
}

impl Bins {
    /// Ranges of one width that begin at multiples of it.
    fn of_width(low: f64, high: f64, width: f64, all_whole: bool) -> Option<Self> {
        let whole = all_whole && width.fract() == 0.0 && width >= 1.0;
        // A value that is a multiple is one, whatever the division leaves.
        let place = |v: f64| {
            let q = v / width;
            if (q - q.round()).abs() <= 1e-9 * q.abs().max(1.0) {
                q.round()
            } else {
                q
            }
        };
        let first = place(low).floor();
        let count = if whole {
            place(high).floor() - first + 1.0
        } else {
            (place(high).ceil() - first).max(1.0)
        };
        // Numbers so large that a step no longer changes them have no ranges.
        if !(1.0..=MAX_BINS as f64).contains(&count) || first.abs() > 1e11 {
            return None;
        }
        let edges = (0..=count as usize).map(|i| clean((first + i as f64) * width));
        Some(Self {
            edges: edges.collect(),
            whole,
        })
    }

    /// As many ranges as asked for. Their ends are round numbers if that is
    /// possible without empty ranges at the ends.
    fn of_count(low: f64, high: f64, count: usize, all_whole: bool) -> Option<Self> {
        let raw = (high - low) / count as f64;
        if raw > 0.0 {
            const FINE: [f64; 14] = [
                1.0, 1.2, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 7.0, 7.5, 8.0, 10.0,
            ];
            let mut width = nice(raw, &FINE);
            for _ in 0..4 {
                if let Some(b) = Self::of_width(low, high, width, all_whole)
                    && b.len() == count
                {
                    return Some(b);
                }
                width = nice(width * 1.001, &FINE);
            }
        }
        let raw = if raw > 0.0 { raw } else { 1.0 / count as f64 };
        // No more digits than a workbook keeps when it compares.
        let digits = |v: f64| format!("{v:.14e}").parse().unwrap_or(v);
        let mut edges: Vec<f64> = (0..=count).map(|i| digits(low + raw * i as f64)).collect();
        if high > low {
            edges[count] = high;
        }
        edges.windows(2).all(|w| w[0] < w[1]).then_some(Self {
            edges,
            whole: false,
        })
    }

    /// Ranges that suit the values: the narrower ones of the rules of
    /// Freedman and Diaconis and of Sturges, with round numbers as ends.
    fn usual(sorted: &[f64], all_whole: bool) -> Option<Self> {
        let (low, high) = (*sorted.first()?, *sorted.last()?);
        let n = sorted.len() as f64;
        let range = high - low;
        let mut raw = range / (n.log2().ceil() + 1.0);
        let middle = quantile(sorted, 0.75) - quantile(sorted, 0.25);
        if middle > 0.0 {
            raw = raw.min(2.0 * middle / n.cbrt());
        }
        raw = raw.max(range / USUAL_BINS);
        if raw <= 0.0 {
            raw = if all_whole || low == 0.0 {
                1.0
            } else {
                low.abs() / 10.0
            };
        }
        let width = if all_whole {
            nice(raw.max(1.0), &[1.0, 2.0, 5.0])
        } else {
            nice(raw, &[1.0, 2.0, 2.5, 5.0])
        };
        Self::of_width(low, high, width, all_whole)
    }

    fn len(&self) -> usize {
        self.edges.len() - 1
    }

    /// Into which range a value falls. One at an end belongs to the range
    /// that begins there; only the last range keeps both of its ends.
    fn place(&self, v: f64) -> usize {
        let before = self.edges.partition_point(|e| *e <= v);
        before.saturating_sub(1).min(self.len() - 1)
    }

    /// The format that tells the ends apart.
    fn format(&self) -> String {
        let width = self.edges[1] - self.edges[0];
        let most = self.edges.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let fits = |dust: f64| {
            (0..=12).find(|p| {
                let by = 10f64.powi(*p);
                let off = |e: &f64| ((e * by).round() / by - e).abs() <= width * dust;
                self.edges.iter().all(off)
            })
        };
        match fits(1e-6).filter(|p| *p <= 6).or_else(|| fits(0.02)) {
            Some(_) if most >= 1e15 => "0.00E+00".to_owned(),
            Some(0) => "#,##0".to_owned(),
            Some(p) => format!("#,##0.{}", "0".repeat(p as usize)),
            None => "0.00E+00".to_owned(),
        }
    }

    fn names(&self, format: &str, lang: &str) -> Vec<String> {
        let say = |v: f64| kheru_view::number_text(v, format, lang);
        let between = if self.edges[0] < 0.0 {
            " \u{2013} "
        } else {
            "\u{2013}"
        };
        self.edges
            .windows(2)
            .map(|w| {
                let end = if self.whole { w[1] - 1.0 } else { w[1] };
                if end <= w[0] {
                    say(w[0])
                } else {
                    format!("{}{between}{}", say(w[0]), say(end))
                }
            })
            .collect()
    }
}

/// What a box shows.
struct Spread {
    count: usize,
    /// The ends of the whiskers.
    low: f64,
    high: f64,
    /// The quarters.
    q1: f64,
    median: f64,
    q3: f64,
    /// What lies beyond the whiskers, the farthest first.
    outside: Vec<f64>,
}

impl Spread {
    fn of(values: &[Option<f64>]) -> Option<Self> {
        let mut v: Vec<f64> = values.iter().flatten().copied().collect();
        v.sort_by(f64::total_cmp);
        let (q1, median, q3) = (quantile(&v, 0.25), quantile(&v, 0.5), quantile(&v, 0.75));
        let reach = (q3 - q1) * 1.5;
        let within = |x: &&f64| (q1 - reach..=q3 + reach).contains(*x);
        // A whisker never ends inside the box.
        let low = v.iter().find(within)?.min(q1);
        let high = v.iter().rev().find(within)?.max(q3);
        let mut outside: Vec<f64> = v.iter().copied().filter(|x| !within(&x)).collect();
        outside.dedup();
        outside.sort_by(|a, b| (b - median).abs().total_cmp(&(a - median).abs()));
        Some(Self {
            count: v.len(),
            low,
            high,
            q1,
            median,
            q3,
            outside,
        })
    }
}

/// The part of a bar between two values that lies above zero, and the one
/// that lies below it.
fn above(a: f64, b: f64) -> f64 {
    b.max(0.0) - a.max(0.0)
}
fn below(a: f64, b: f64) -> f64 {
    a.min(0.0) - b.min(0.0)
}

impl Builder<'_> {
    /// Says what was given although the chart has no use for it.
    pub(crate) fn unused(&mut self, word: &str, path: &str, given: &[(impl AsRef<str>, bool)]) {
        for (key, _) in given.iter().filter(|(_, g)| *g) {
            let key = key.as_ref();
            let name = key.rsplit('/').next().unwrap_or(key);
            self.warn(
                &format!("{path}/{key}"),
                format!("\"{name}\" is not used by a {word}"),
                None,
            );
        }
    }

    /// A histogram. The number of values was looked at before.
    pub(crate) fn histogram(
        &mut self,
        e: &ChartEl,
        (frame, ink): (Rect, Color),
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let [spec] = e.series.as_slice() else {
            self.error(
                &format!("{path}/series"),
                "a histogram shows one series",
                Some("to compare groups take a \"box_plot\", or a chart for each"),
            );
            return;
        };
        self.unused(
            "histogram",
            path,
            &[
                ("categories", !e.categories.is_empty()),
                ("totals", !e.totals.is_empty()),
                ("stacking", e.stacking != Stacking::None),
                ("y2_axis", e.y2_axis != AxisSpec::default()),
                ("x_axis/min", e.x_axis.min.is_some()),
                ("x_axis/max", e.x_axis.max.is_some()),
                ("x_axis/step", e.x_axis.step.is_some()),
                ("x_axis/log", e.x_axis.log.is_some()),
                ("smooth", e.smooth),
                ("filled", e.filled),
                ("markers", e.markers.is_some()),
                ("hole", e.hole.is_some()),
                ("series/0/x", !spec.x.is_empty()),
                ("series/0/sizes", !spec.sizes.is_empty()),
                ("series/0/kind", spec.kind.is_some()),
                ("series/0/axis", spec.axis != AxisChoice::Primary),
                ("series/0/dash", spec.dash.is_some()),
                ("series/0/trendline", spec.trendline.is_some()),
            ],
        );
        let mut sorted: Vec<f64> = spec.values.iter().flatten().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let at = format!("{path}/series/0/values");
        let (Some(&low), Some(&high)) = (sorted.first(), sorted.last()) else {
            self.error(&at, "the series has no values", None);
            return;
        };
        if low < -LARGEST || high > LARGEST {
            self.error(&at, "a value is too large to be drawn", None);
            return;
        }
        let all_whole = sorted.iter().all(|v| v.fract() == 0.0 && v.abs() < 1e11);
        let bins = match (e.bins, e.bin_width) {
            (Some(_), Some(_)) => {
                self.error(
                    &format!("{path}/bin_width"),
                    "a histogram takes \"bins\" or \"bin_width\", not both",
                    None,
                );
                return;
            }
            (Some(n), None) => {
                let n = usize::from(n);
                if !(1..=MAX_BINS).contains(&n) {
                    self.error(
                        &format!("{path}/bins"),
                        format!("a histogram has 1 to {MAX_BINS} ranges"),
                        None,
                    );
                    return;
                }
                Bins::of_count(low, high, n, all_whole)
            }
            (None, Some(w)) => {
                let at = format!("{path}/bin_width");
                if !(w > 0.0 && w <= LARGEST) {
                    self.error(&at, "the width of a range must be above zero", None);
                    return;
                }
                let needed = (high - low) / w;
                if needed > MAX_BINS as f64 {
                    self.error(
                        &at,
                        format!(
                            "ranges as narrow as {w} would be more than {MAX_BINS} from {low} to {high}"
                        ),
                        Some("choose wider ones, or leave it out"),
                    );
                    return;
                }
                Bins::of_width(low, high, w, all_whole)
            }
            (None, None) => Bins::usual(&sorted, all_whole),
        };
        let Some(bins) = bins else {
            self.error(
                &at,
                "the values cannot be parted into ranges",
                Some("they differ too little for their size, or need more than 100 ranges"),
            );
            return;
        };
        let mut counts = vec![0u32; bins.len()];
        for v in &sorted {
            counts[bins.place(*v)] += 1;
        }

        let asked = self.format_asked(e.x_axis.format.as_ref(), &format!("{path}/x_axis/format"));
        let lang = self.lang.clone().unwrap_or_default();
        let format = asked.unwrap_or_else(|| bins.format());
        let categories = bins.names(&format, &lang);
        let most = counts.iter().copied().max().unwrap_or(0);

        // From here it is a chart with columns like any other.
        let mut plain = ChartEl {
            kind: ChartKind::Column,
            categories,
            bins: None,
            bin_width: None,
            totals: Vec::new(),
            stacking: Stacking::None,
            gap: Some(e.gap.unwrap_or(4)),
            x_axis: AxisSpec {
                format: None,
                min: None,
                max: None,
                step: None,
                log: None,
                ..e.x_axis.clone()
            },
            y2_axis: AxisSpec::default(),
            smooth: false,
            filled: false,
            markers: None,
            hole: None,
            ..e.clone()
        };
        let name = name_of(&spec.name, "Count");
        plain.series = vec![SeriesSpec {
            name: name.clone(),
            values: counts.iter().map(|n| Some(f64::from(*n))).collect(),
            color: spec.color,
            colors: spec.colors.clone(),
            labels: spec.labels.clone(),
            ..SeriesSpec::default()
        }];
        // Nobody counts in halves.
        if most <= 5 && plain.y_axis.step.is_none() && plain.y_axis.log.is_none() {
            plain.y_axis.step = Some(1.0);
        }
        // A range with nothing in it needs no number that says so.
        let quiet = |l: &mut Labels| {
            if let Some(LabelSpec {
                format: f @ None, ..
            }) = &mut l.0
                && e.format.is_none()
            {
                *f = Some("#,##0;;".into());
            }
        };
        quiet(&mut plain.labels);
        plain.series[0].labels.iter_mut().for_each(quiet);
        if e.alt.as_deref().is_none_or(|a| a.trim().is_empty()) {
            let exact = usual_format(&sorted);
            let say = |v: f64| kheru_view::number_text(v, &exact, &lang);
            let top = counts.iter().position(|n| *n == most).unwrap_or(0);
            plain.alt = Some(format!(
                "histogram: {}; {} values from {} to {}, most of them ({most}) in {}",
                e.title.as_deref().unwrap_or(&name),
                sorted.len(),
                say(low),
                say(high),
                plain.categories[top],
            ));
        }
        let before = out.len();
        self.chart(&plain, frame, ink, path, ph, out);

        // The workbook holds the values and counts them itself.
        for shape in out.iter_mut().skip(before) {
            let ShapeKind::Chart(chart, _) = &mut shape.kind else {
                continue;
            };
            let all = format!("B$2:B${}", spec.values.len() + 1);
            // The outer ranges take whatever lies beyond them, as `place`
            // does with what is off by a trace.
            let last = bins.len() - 1;
            let formulas = bins.edges.windows(2).enumerate().map(|(i, w)| {
                let from = (i > 0).then(|| format!("{all},\">=\"&{}", number(w[0])));
                let to = (i < last).then(|| format!("{all},\"<\"&{}", number(w[1])));
                match (from, to) {
                    (None, None) => format!("COUNT({all})"),
                    (Some(one), None) | (None, Some(one)) => format!("COUNTIF({one})"),
                    (Some(from), Some(to)) => format!("COUNTIFS({from},{to})"),
                }
            });
            if let Some(s) = chart.plots.first_mut().and_then(|p| p.series.first_mut()) {
                s.formulas = formulas.collect();
            }
            chart.source = vec![SourceColumn {
                name: "Values".into(),
                cells: spec
                    .values
                    .iter()
                    .map(|v| v.map_or(CellValue::Empty, CellValue::Number))
                    .collect(),
            }];
        }
    }

    /// Bars from the largest to the smallest, and a line that says which
    /// share of the whole they make up together. The number of values and
    /// the names were looked at before.
    pub(crate) fn pareto(
        &mut self,
        e: &ChartEl,
        categories: Vec<String>,
        (frame, ink): (Rect, Color),
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let [spec] = e.series.as_slice() else {
            self.error(
                &format!("{path}/series"),
                "a pareto chart shows one series",
                None,
            );
            return;
        };
        self.unused(
            "pareto chart",
            path,
            &[
                ("stacking", e.stacking != Stacking::None),
                ("totals", !e.totals.is_empty()),
                ("y_axis/log", e.y_axis.log.is_some()),
                ("y2_axis/log", e.y2_axis.log.is_some()),
                ("series/0/kind", spec.kind.is_some()),
                ("series/0/axis", spec.axis != AxisChoice::Primary),
                ("series/0/trendline", spec.trendline.is_some()),
            ],
        );
        let mut order: Vec<(usize, f64)> = Vec::new();
        for (i, value) in spec.values.iter().enumerate() {
            match value {
                Some(v) if !(0.0..=LARGEST).contains(v) => {
                    self.error(
                        &format!("{path}/series/0/values/{i}"),
                        "the values of a pareto chart are parts of a whole and not below zero",
                        Some("a \"waterfall\" shows what adds and what takes away"),
                    );
                    return;
                }
                v => order.push((i, v.unwrap_or(0.0))),
            }
        }
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        let total: f64 = order.iter().map(|o| o.1).sum();
        if total <= 0.0 {
            self.error(
                &format!("{path}/series/0/values"),
                "the values add up to nothing",
                None,
            );
            return;
        }
        let mut sum = 0.0;
        let shares: Vec<f64> = order
            .iter()
            .map(|o| {
                sum += o.1;
                (sum / total).min(1.0)
            })
            .collect();
        let mut plain = ChartEl {
            kind: ChartKind::Column,
            categories: order.iter().map(|o| categories[o.0].clone()).collect(),
            stacking: Stacking::None,
            totals: Vec::new(),
            gap: Some(e.gap.unwrap_or(30)),
            legend: match e.legend {
                LegendPos::Auto => LegendPos::None,
                other => other,
            },
            ..e.clone()
        };
        plain.y_axis.log = None;
        // Both axes end at the whole, so that the line starts at the top of
        // the first bar and can be read against the bars.
        plain.y_axis.min = plain.y_axis.min.or(Some(0.0));
        plain.y_axis.max = plain.y_axis.max.or(Some(total));
        if !e.labels.1 && e.labels.0.is_none() && spec.labels.is_none() {
            plain.labels = Labels::default();
        }
        let shown = spec
            .labels
            .clone()
            .or_else(|| (e.labels.0.is_some() || e.labels.1).then(|| e.labels.clone()))
            .unwrap_or(Labels(Some(LabelSpec::default()), false));
        if shown.0.is_some() && e.y_axis == AxisSpec::default() {
            plain.y_axis.hidden = Some(true);
            plain.y_axis.gridlines = Some(false);
        }
        plain.labels = Labels::default();
        plain.y2_axis = AxisSpec {
            min: Some(e.y2_axis.min.unwrap_or(0.0)),
            max: Some(e.y2_axis.max.unwrap_or(1.0)),
            format: Some(e.y2_axis.format.clone().unwrap_or_else(|| "0%".into())),
            step: Some(e.y2_axis.step.unwrap_or(0.2)),
            log: None,
            ..e.y2_axis.clone()
        };
        let name = name_of(&spec.name, "Value");
        plain.series = vec![
            SeriesSpec {
                name: name.clone(),
                values: order.iter().map(|o| Some(o.1)).collect(),
                color: spec.color,
                colors: order
                    .iter()
                    .map(|o| spec.colors.get(o.0).copied().flatten())
                    .collect(),
                labels: Some(shown),
                finish: spec.finish.clone(),
                ..SeriesSpec::default()
            },
            SeriesSpec {
                name: "Together".into(),
                values: shares.iter().map(|s| Some(*s)).collect(),
                kind: Some(ChartKind::Line),
                axis: AxisChoice::Secondary,
                dash: spec.dash,
                ..SeriesSpec::default()
            },
        ];
        if e.alt.as_deref().is_none_or(|a| a.trim().is_empty()) {
            // What people want to know: how few make up most of it.
            let most = shares.iter().position(|s| *s >= 0.8 - 1e-9).unwrap_or(0);
            let lang = self.lang.clone().unwrap_or_default();
            let share = kheru_view::number_text(shares[most], "0%", &lang);
            let names: Vec<&str> = plain.categories[..=most]
                .iter()
                .take(TOLD)
                .map(String::as_str)
                .collect();
            let more = match (most + 1).saturating_sub(TOLD) {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            plain.alt = Some(
                format!(
                    "pareto chart: {}; {}{more} make up {share} of it",
                    e.title.as_deref().unwrap_or(&name),
                    names.join(", "),
                )
                .chars()
                .take(crate::layout::MAX_ALT)
                .collect(),
            );
        }
        let before = out.len();
        self.chart(&plain, frame, ink, path, ph, out);

        // The workbook works the shares out itself.
        for shape in out.iter_mut().skip(before) {
            let ShapeKind::Chart(chart, _) = &mut shape.kind else {
                continue;
            };
            let last = order.len() + 1;
            // The line starts at the top of the first bar, where its label
            // would be.
            let back = self.ground_rgb();
            let color = |s: &c::Series| {
                let own = s.point_colors.first().copied().flatten().or(s.color);
                self.design
                    .rgb_over(&own.unwrap_or(chart.style.palette[0]), back)
            };
            if let Some(s) = chart.plots.first_mut().and_then(|p| p.series.first_mut())
                && s.labels.as_ref().is_some_and(|l| l.position.is_none())
            {
                let on = color(s);
                let (light, dark) = ([255, 255, 255], [17, 24, 39]);
                let better = kheru_ooxml::color::contrast(light, on)
                    >= kheru_ooxml::color::contrast(dark, on);
                let [r, g, b] = if better { light } else { dark };
                s.point_labels = vec![c::PointLabel {
                    position: Some("inEnd"),
                    look: Some(kheru_ooxml::text::RunProps {
                        fill: Some(kheru_ooxml::drawing::Fill::Solid(
                            kheru_ooxml::color::Color::rgb(r, g, b),
                        )),
                        ..kheru_ooxml::text::RunProps::default()
                    }),
                    ..c::PointLabel::default()
                }];
            }
            let line = chart.plots.iter_mut().flat_map(|p| &mut p.series).nth(1);
            if let Some(s) = line {
                s.formulas = (2..=last)
                    .map(|r| format!("SUM(B$2:B{r})/SUM(B$2:B${last})"))
                    .collect();
            }
        }
    }

    /// A box plot. The number of values and the names were looked at before.
    pub(crate) fn boxes(
        &mut self,
        e: &ChartEl,
        categories: Vec<String>,
        (frame, ink): (Rect, Color),
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let [spec] = e.series.as_slice() else {
            self.error(
                &format!("{path}/series"),
                "a box plot shows one series",
                Some("give each group a category and a list in \"samples\" of its own"),
            );
            return;
        };
        self.unused(
            "box plot",
            path,
            &[
                ("stacking", e.stacking != Stacking::None),
                (
                    "legend",
                    !matches!(e.legend, LegendPos::Auto | LegendPos::None),
                ),
                (
                    "highlight",
                    e.highlight.0.iter().any(|h| !h.trim().is_empty()),
                ),
                ("labels", e.labels.0.is_some()),
                ("y2_axis", e.y2_axis != AxisSpec::default()),
                ("y_axis/log", e.y_axis.log.is_some()),
                ("smooth", e.smooth),
                ("filled", e.filled),
                ("markers", e.markers.is_some()),
                ("hole", e.hole.is_some()),
                ("colors/2", e.colors.len() > 2),
                ("series/0/x", !spec.x.is_empty()),
                ("series/0/sizes", !spec.sizes.is_empty()),
                ("series/0/kind", spec.kind.is_some()),
                ("series/0/axis", spec.axis != AxisChoice::Primary),
                ("series/0/dash", spec.dash.is_some()),
                ("series/0/trendline", spec.trendline.is_some()),
                (
                    "series/0/labels",
                    spec.labels.as_ref().is_some_and(|l| l.0.is_some()),
                ),
            ],
        );
        let at = |i: usize| format!("{path}/series/0/samples/{i}");
        let mut all: Vec<Option<Spread>> = Vec::new();
        for (i, values) in spec.samples.iter().enumerate() {
            if values.iter().flatten().any(|v| v.abs() > LARGEST) {
                self.error(&at(i), "a value is too large to be drawn", None);
                return;
            }
            let mut spread = Spread::of(values);
            match &mut spread {
                None => self.warn(
                    &at(i),
                    format!("\"{}\" has no values and stays empty", categories[i]),
                    None,
                ),
                Some(s) => {
                    if s.count < FEW {
                        self.warn(
                            &at(i),
                            format!(
                                "\"{}\" has only {} values; its box says more than is known",
                                categories[i], s.count
                            ),
                            Some("show so few values themselves, as a scatter chart"),
                        );
                    }
                    if s.outside.len() > MAX_OUTLIERS {
                        self.warn(
                            &at(i),
                            format!(
                                "of {} values beyond the whiskers the {MAX_OUTLIERS} farthest are drawn",
                                s.outside.len()
                            ),
                            None,
                        );
                        s.outside.truncate(MAX_OUTLIERS);
                    }
                }
            }
            all.push(spread);
        }
        let ends = all.iter().flatten().flat_map(|s| {
            let outside = s.outside.iter().copied();
            outside.chain([s.low, s.high])
        });
        let Some((low, high)) = ends.fold(None, |r: Option<(f64, f64)>, v| {
            Some(r.map_or((v, v), |(a, b)| (a.min(v), b.max(v))))
        }) else {
            self.error(
                &format!("{path}/series/0/samples"),
                "the series has no values",
                None,
            );
            return;
        };

        // As exact as what was measured.
        let shown: Vec<f64> = spec.samples.iter().flatten().flatten().copied().collect();
        let usual = usual_format(&shown);
        let asked = self.format_asked(e.format.as_ref(), &format!("{path}/format"));
        let plain = asked.clone().unwrap_or(usual);

        // The workbook: A the names, B how many values there are, C to G the
        // ends and the quarters, H and I how far the whiskers reach.
        let source_column =
            |name: &str, format: &str, f: &dyn Fn(&Spread, usize) -> (String, f64)| SourceColumn {
                name: name.to_owned(),
                cells: all
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        s.as_ref().map_or(CellValue::Empty, |s| {
                            let (formula, value) = f(s, i + 2);
                            made(formula, value, format)
                        })
                    })
                    .collect(),
            };
        let given = |v: f64| (String::new(), v);
        let source = vec![
            source_column(&name_of(&spec.name, "Values"), "#,##0", &|s, _| {
                given(s.count as f64)
            }),
            source_column("Lower end", &plain, &|s, _| given(s.low)),
            source_column("First quarter", &plain, &|s, _| given(s.q1)),
            source_column("Median", &plain, &|s, _| given(s.median)),
            source_column("Third quarter", &plain, &|s, _| given(s.q3)),
            source_column("Upper end", &plain, &|s, _| given(s.high)),
            source_column("Down", &plain, &|s, r| (format!("D{r}-C{r}"), s.q1 - s.low)),
            source_column("Up", &plain, &|s, r| (format!("G{r}-F{r}"), s.high - s.q3)),
        ];
        let rows = |f: &dyn Fn(&Spread, usize) -> (String, f64)| {
            all.iter()
                .enumerate()
                .map(|(i, s)| match s {
                    Some(s) => {
                        let (formula, value) = f(s, i + 2);
                        (formula, Some(value))
                    }
                    None => (String::new(), None),
                })
                .unzip::<String, Option<f64>, Vec<_>, Vec<_>>()
        };

        let color = spec
            .color
            .or(e.colors.first().copied())
            .map(|p| p.0)
            .or_else(|| Paint::parse("accent1").ok())
            .unwrap_or(ink);
        let second = e.colors.get(1).map(|p| p.0);
        let light = |c: Color| c.lighter(0.5);
        let mut bars: Vec<Series> = Vec::new();
        let mut add = |name: &str,
                       color: Option<(Color, bool)>,
                       (formulas, values): (Vec<String>, Vec<Option<f64>>)| {
            let own = |upper: bool| {
                let all = spec.colors.iter();
                all.map(|p| p.map(|p| if upper { light(p.0) } else { p.0 }))
                    .collect()
            };
            bars.push(Series {
                name: name.to_owned(),
                values,
                formulas,
                color: color.map(|c| c.0),
                hidden: color.is_none(),
                point_colors: color.map_or_else(Vec::new, |c| own(c.1)),
                ..Series::default()
            });
        };
        add(
            "Base",
            None,
            rows(&|s, r| {
                let value = s.q1.max(0.0) + s.q3.min(0.0);
                (format!("MAX(0,D{r})+MIN(0,F{r})"), value)
            }),
        );
        // The two halves meet at the median. One that crosses zero is two
        // bars that meet there; those below zero are stacked downwards.
        let lower = Some((color, false));
        let upper = Some((second.unwrap_or_else(|| light(color)), true));
        let up = |a: char, b: char, r: usize| format!("MAX(0,{b}{r})-MAX(0,{a}{r})");
        let down = |a: char, b: char, r: usize| format!("MIN(0,{a}{r})-MIN(0,{b}{r})");
        add(
            "To the median",
            lower,
            rows(&|s, r| (up('D', 'E', r), above(s.q1, s.median))),
        );
        add(
            "From the median",
            upper,
            rows(&|s, r| (up('E', 'F', r), above(s.median, s.q3))),
        );
        add(
            "From the median, below zero",
            upper,
            rows(&|s, r| (down('E', 'F', r), below(s.median, s.q3))),
        );
        add(
            "To the median, below zero",
            lower,
            rows(&|s, r| (down('D', 'E', r), below(s.q1, s.median))),
        );

        // The whiskers hang on lines nobody sees.
        let whisker = if spec.colors.iter().any(Option::is_some) {
            ink
        } else {
            color
        };
        let hung = |name: &str, up: bool| {
            let (formulas, values) = rows(&|s, r| {
                if up {
                    (format!("F{r}"), s.q3)
                } else {
                    (format!("D{r}"), s.q1)
                }
            });
            // One without length would leave its cap on the box.
            let reach = |s: &Spread| {
                let long = if up { s.high - s.q3 } else { s.q1 - s.low };
                (long > 0.0).then_some(long)
            };
            Series {
                name: name.to_owned(),
                values,
                formulas,
                hidden: true,
                error_bars: Some(ErrorBars {
                    up,
                    lengths: all.iter().map(|s| s.as_ref().and_then(reach)).collect(),
                    column: if up { 7 } else { 6 },
                    color: whisker,
                }),
                ..Series::default()
            }
        };
        let mut lines = vec![hung("Lower whisker", false), hung("Upper whisker", true)];
        let dots = |name: String, values: Vec<Option<f64>>| Series {
            name,
            values,
            color: Some(color),
            point_colors: spec.colors.iter().map(|p| p.map(|p| p.0)).collect(),
            points_only: true,
            ..Series::default()
        };
        // A box without height cannot be seen: a point stands for it.
        let flat = |s: &Option<Spread>| s.as_ref().filter(|s| s.q1 == s.q3).map(|s| s.median);
        let flats: Vec<Option<f64>> = all.iter().map(flat).collect();
        if flats.iter().any(Option::is_some) {
            lines.push(dots("Without a box".into(), flats));
        }
        let most = all.iter().flatten().map(|s| s.outside.len()).max();
        for k in 0..most.unwrap_or(0) {
            let value = |s: &Option<Spread>| s.as_ref()?.outside.get(k).copied();
            lines.push(dots(
                format!("Beyond {}", k + 1),
                all.iter().map(value).collect(),
            ));
        }

        let mut category_axis = self.axis(&e.x_axis, false, true, None, &format!("{path}/x_axis"));
        category_axis.reversed = e.x_axis.reversed;
        let mut value_axis = self.axis(
            &e.y_axis,
            true,
            false,
            asked.as_ref(),
            &format!("{path}/y_axis"),
        );
        value_axis.log_base = None;
        // The bars would draw the axis to zero, however far away that is, and
        // not every program leaves room for the whiskers. Here the length
        // from zero says nothing, so the axis has zero only if it is near.
        let range = high - low;
        if range > 0.0 {
            let near = |v: f64| if v.abs() <= range * 0.5 { 0.0 } else { v };
            let (low, high) = if low > 0.0 {
                (near(low), high)
            } else if high < 0.0 {
                (low, near(high))
            } else {
                (low, high)
            };
            let step = nice((high - low) / 5.0, &[1.0, 2.0, 2.5, 5.0]);
            let (a, b) = ((low / step).floor() * step, (high / step).ceil() * step);
            if a.abs().max(b.abs()) / step < 1e9 {
                value_axis.min = value_axis.min.or(Some(clean(a)));
                value_axis.max = value_axis.max.or(Some(clean(b)));
            }
        }
        let mut style = self.chart_style(ink);
        style.text.lang.clone_from(&self.lang);

        let own;
        let e = if e.alt.as_deref().is_none_or(|a| a.trim().is_empty()) {
            let lang = self.lang.clone().unwrap_or_default();
            let say = |v: f64| kheru_view::number_text(v, &plain, &lang);
            let mut told: Vec<String> = categories
                .iter()
                .zip(&all)
                .filter_map(|(name, s)| s.as_ref().map(|s| (name, s)))
                .take(TOLD)
                .map(|(name, s)| {
                    let (a, b) = (say(s.q1), say(s.q3));
                    format!("{name}: median {}, half from {a} to {b}", say(s.median))
                })
                .collect();
            let count = all.iter().flatten().count();
            if count > TOLD {
                told.push(format!("and {} more", count - TOLD));
            }
            let title = e.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
            let title = title.map_or(String::new(), |t| format!(" {t};"));
            own = ChartEl {
                alt: Some(
                    format!("box plot:{title} {}", told.join("; "))
                        .chars()
                        .take(crate::layout::MAX_ALT)
                        .collect(),
                ),
                ..e.clone()
            };
            &own
        } else {
            e
        };
        let chart = Chart {
            title: e.title.clone().filter(|t| !t.trim().is_empty()),
            categories,
            plots: vec![
                Plot {
                    kind: PlotKind::Bar {
                        horizontal: false,
                        grouping: c::Grouping::Stacked,
                        gap_width: e.gap.unwrap_or(100).min(500),
                    },
                    series: bars,
                    secondary: false,
                    labels: None,
                },
                Plot {
                    kind: PlotKind::Line {
                        grouping: c::Grouping::Standard,
                        smooth: false,
                        markers: false,
                    },
                    series: lines,
                    secondary: false,
                    labels: None,
                },
            ],
            legend: None,
            category_axis,
            value_axis,
            secondary_axis: c::Axis::default(),
            plot_area: None,
            source,
            style,
        };
        self.finish_chart(e, chart, frame, path, ph, out);
    }
}

/// A number as a formula has it. One below zero stands in brackets.
fn number(v: f64) -> String {
    if v < 0.0 {
        format!("({v})")
    } else {
        v.to_string()
    }
}
