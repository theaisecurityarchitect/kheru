//! Waterfall and funnel charts.
//!
//! PowerPoint has kinds of its own for them, which only its newer versions
//! draw and no other program does. Here they are made of stacked bars that
//! stand on bars nobody sees: every program shows them, and they can come
//! step by step. The workbook holds what the author gave and formulas for the
//! rest, so a number that is changed there moves the bars and their labels.

use std::collections::HashSet;

use kheru_ooxml::chart::{
    self as c, Chart, DataLabels, Plot, PlotKind, PointLabel, Series, SourceColumn,
};
use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::Fill;
use kheru_ooxml::text::RunProps;
use kheru_ooxml::workbook::CellValue;

use crate::layout::Builder;
use crate::model::{AxisChoice, AxisSpec, ChartEl, ChartKind, LegendPos, Stacking};
use crate::scene::{Ph, Rect, Shape};
use crate::values::Paint;

/// How many unknown names get a hint.
const HINTS: usize = 5;

/// A format for numbers that have none: as many places as the values need,
/// but no more than three, unless they are so small that nothing would be
/// left of them.
pub(crate) fn usual_format(values: &[f64]) -> String {
    let most = values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let limit = if most > 0.0 {
        // Three digits of the largest value.
        (2.0 - most.log10().floor()).max(3.0)
    } else {
        3.0
    };
    if limit > 12.0 {
        return "0.00E+00".to_owned();
    }
    let limit = limit as usize;
    let places = (0..=limit)
        .find(|p| {
            let by = 10f64.powi(*p as i32);
            values
                .iter()
                .all(|v| ((v * by).round() / by - v).abs() <= v.abs() * 1e-9)
        })
        .unwrap_or(limit);
    if places == 0 {
        "#,##0".to_owned()
    } else {
        format!("#,##0.{}", "0".repeat(places))
    }
}

/// The same format with a sign before what is added and what is taken away.
/// One that has parts or conditions of its own stays as it is.
fn signed(format: &str) -> String {
    if crate::parts::format_parts(format) != Some(1) {
        return format.to_owned();
    }
    // A colour stands in front of everything else.
    let mut at = 0;
    while let Some(inner) = format[at..]
        .strip_prefix('[')
        .and_then(|f| f.split(']').next())
    {
        if inner.starts_with(['<', '>', '=']) {
            return format.to_owned();
        }
        if inner.starts_with('$')
            || matches!(
                inner.to_lowercase().as_str(),
                "h" | "hh" | "m" | "mm" | "s" | "ss"
            )
        {
            break;
        }
        at += inner.len() + 2;
    }
    let (color, rest) = format.split_at(at);
    // The author may have written the sign already.
    let digits = rest.find(['0', '#', '?']).unwrap_or(rest.len());
    let before = &rest[..digits];
    let sign = ["\"+\"", "\"-\"", "\\+", "\\-"]
        .iter()
        .find_map(|s| before.find(s).map(|i| (i, s.len())))
        .or_else(|| {
            let mut quoted = false;
            before.char_indices().find_map(|(i, c)| {
                quoted ^= c == '"';
                (!quoted && matches!(c, '+' | '-')).then_some((i, 1))
            })
        });
    if let Some((at, long)) = sign {
        let (left, right) = (&rest[..at], &rest[at + long..]);
        return format!("{color}{left}+{right};{color}{left}-{right};{color}{left}{right}");
    }
    format!("{color}+{rest};{color}-{rest};{format}")
}

/// A bar of a waterfall: where it starts and where it ends.
#[derive(Clone, Copy)]
struct Step {
    from: f64,
    to: f64,
    /// What the author gave, or what was worked out for a total. Not the
    /// difference of the two, which is not exactly the same.
    value: Option<f64>,
    total: bool,
}

impl Step {
    fn low(self) -> f64 {
        self.from.min(self.to)
    }
    fn high(self) -> f64 {
        self.from.max(self.to)
    }
    /// What lies above zero, and what lies below it as a number less than
    /// zero.
    fn above(self) -> f64 {
        self.high().max(0.0) - self.low().max(0.0)
    }
    fn below(self) -> f64 {
        self.low().min(0.0) - self.high().min(0.0)
    }
    /// What holds it in place.
    fn base(self) -> f64 {
        self.low().max(0.0) + self.high().min(0.0)
    }
}

pub(crate) fn made(formula: String, value: f64, format: &str) -> CellValue {
    CellValue::Made {
        formula: (!formula.is_empty()).then_some(formula),
        value,
        format: format.to_owned(),
    }
}

impl Builder<'_> {
    /// A waterfall or a funnel. The number of values and the names were
    /// looked at before.
    pub(crate) fn bridge(
        &mut self,
        e: &ChartEl,
        categories: Vec<String>,
        (frame, ink): (Rect, Color),
        path: &str,
        ph: Option<Ph>,
        out: &mut Vec<Shape>,
    ) {
        let word = e.kind.as_str();
        let [series] = e.series.as_slice() else {
            self.error(
                &format!("{path}/series"),
                format!("a {word} shows one series"),
                None,
            );
            return;
        };
        // The labels of the series win over those of the chart.
        let own;
        let (e, labels) = match &series.labels {
            Some(l) => {
                own = ChartEl {
                    labels: l.clone(),
                    ..e.clone()
                };
                (&own, "series/0/labels")
            }
            None => (e, "labels"),
        };
        let asked = e.labels.0.as_ref();
        for (key, given) in [
            ("stacking", e.stacking != Stacking::None),
            (
                "legend",
                !matches!(e.legend, LegendPos::Auto | LegendPos::None),
            ),
            (
                "highlight",
                e.highlight.0.iter().any(|h| !h.trim().is_empty()),
            ),
            ("y2_axis", e.y2_axis != AxisSpec::default()),
            (
                "x_axis",
                e.kind == ChartKind::Funnel && e.x_axis != AxisSpec::default(),
            ),
            ("y_axis/log", e.y_axis.log.is_some()),
            ("smooth", e.smooth),
            ("filled", e.filled),
            ("markers", e.markers.is_some()),
            ("hole", e.hole.is_some()),
            (
                "totals",
                e.kind == ChartKind::Funnel && !e.totals.is_empty(),
            ),
            ("series/0/kind", series.kind.is_some()),
            ("series/0/axis", series.axis != AxisChoice::Primary),
            ("series/0/trendline", series.trendline.is_some()),
            ("series/0/dash", series.dash.is_some()),
            (
                &format!("{labels}/position"),
                asked.is_some_and(|l| l.position != Default::default()),
            ),
            (
                &format!("{labels}/category"),
                asked.is_some_and(|l| l.category),
            ),
            (
                &format!("{labels}/percent"),
                e.kind == ChartKind::Waterfall && asked.is_some_and(|l| l.percent),
            ),
        ] {
            if given {
                let name = key.rsplit('/').next().unwrap_or(key);
                self.warn(
                    &format!("{path}/{key}"),
                    format!("\"{name}\" is not used by a {word}"),
                    None,
                );
            }
        }
        let chart = if e.kind == ChartKind::Funnel {
            self.funnel(e, categories, frame, ink, path)
        } else {
            self.waterfall(e, categories, ink, path)
        };
        if let Some(chart) = chart {
            self.finish_chart(e, chart, frame, path, ph, out);
        }
    }

    /// A format somebody asked for, if it is one.
    pub(crate) fn format_asked(&mut self, format: Option<&String>, at: &str) -> Option<String> {
        let f = format?;
        if crate::parts::is_number_format(f) {
            return Some(f.clone());
        }
        self.error(
            at,
            format!("\"{f}\" is not a number format"),
            Some("for example \"#,##0\", \"0.0\" or \"0%\""),
        );
        None
    }

    /// The formats of the values and of their shares: the ones asked for, or
    /// those that suit them. The format of the labels is for what they show.
    fn number_formats(
        &mut self,
        e: &ChartEl,
        values: &[f64],
        percent: bool,
        path: &str,
    ) -> (String, String) {
        let own = e.labels.0.as_ref().and_then(|l| l.format.as_ref());
        let key = if e.series[0].labels.is_some() {
            "series/0/labels/format"
        } else {
            "labels/format"
        };
        let labels = self.format_asked(own, &format!("{path}/{key}"));
        let chart = self.format_asked(e.format.as_ref(), &format!("{path}/format"));
        let (values_as, shares_as) = if percent {
            (chart, labels)
        } else {
            (labels.or(chart), None)
        };
        (
            values_as.unwrap_or_else(|| usual_format(values)),
            shares_as.unwrap_or_else(|| "0%".to_owned()),
        )
    }

    fn waterfall(
        &mut self,
        e: &ChartEl,
        categories: Vec<String>,
        ink: Color,
        path: &str,
    ) -> Option<Chart> {
        let spec = &e.series[0];
        if e.totals.len() > categories.len() {
            self.error(
                &format!("{path}/totals"),
                format!(
                    "{} totals for {} categories",
                    e.totals.len(),
                    categories.len()
                ),
                None,
            );
            return None;
        }
        let names: HashSet<&str> = categories.iter().map(String::as_str).collect();
        let totals: HashSet<&str> = e.totals.iter().map(String::as_str).collect();
        let is_total: Vec<bool> = categories
            .iter()
            .map(|c| totals.contains(c.as_str()))
            .collect();
        let unknown = e.totals.iter().enumerate();
        for (n, (i, name)) in unknown
            .filter(|(_, t)| !names.contains(t.as_str()))
            .enumerate()
        {
            // To look for a name like it takes a while.
            let near = (n < HINTS)
                .then(|| crate::decode::closest(name, categories.iter().map(String::as_str)))
                .flatten();
            let hint = near.map(|n| format!("did you mean \"{n}\"?"));
            let short: String = name.chars().take(80).collect();
            self.error(
                &format!("{path}/totals/{i}"),
                format!("no category is named \"{short}\""),
                hint.as_deref(),
            );
        }
        if let Some(i) = (3..e.colors.len()).next() {
            self.warn(
                &format!("{path}/colors/{i}"),
                "a waterfall has three colours: for what is added, for what is taken away and for the totals",
                None,
            );
        }

        // Where each bar starts and ends.
        let mut level = 0.0f64;
        let mut steps: Vec<Step> = Vec::new();
        for (i, total) in is_total.iter().copied().enumerate() {
            let at = format!("{path}/series/0/values/{i}");
            let value = spec.values.get(i).copied().flatten();
            let step = match (total, value) {
                (true, None) => Step {
                    from: 0.0,
                    to: level,
                    value: Some(level),
                    total,
                },
                (true, Some(v)) => {
                    let off = (v - level).abs() > 1e-6 * v.abs().max(level.abs()).max(1e-9);
                    if i > 0 && off {
                        self.warn(
                            &at,
                            format!(
                                "the total \"{}\" is {v}, but the steps before it lead to {}",
                                categories[i],
                                (level * 1e6).round() / 1e6
                            ),
                            Some("write null to have it worked out"),
                        );
                    }
                    Step {
                        from: 0.0,
                        to: v,
                        value,
                        total,
                    }
                }
                (false, Some(v)) => Step {
                    from: level,
                    to: level + v,
                    value,
                    total,
                },
                (false, None) => {
                    self.warn(
                        &at,
                        format!("the step \"{}\" has no value", categories[i]),
                        Some("a sum is worked out for the categories named in \"totals\""),
                    );
                    // It stays where the step before it ended.
                    Step {
                        from: level,
                        to: level,
                        value: None,
                        total,
                    }
                }
            };
            level = step.to;
            if !level.is_finite() || level.abs() > 1e100 {
                self.error(&at, "the sum of the steps is too large", None);
                return None;
            }
            steps.push(step);
        }

        let sizes: Vec<f64> = steps.iter().filter_map(|s| s.value).collect();
        let (plain, _) = self.number_formats(e, &sizes, false, path);
        let change = signed(&plain);

        // The workbook: A the names, B what each step changes, C the level
        // it leads to, then the bars. The first step starts at zero.
        let rows = |f: &dyn Fn(&Step, String, String) -> (String, f64)| -> (Vec<String>, Vec<Option<f64>>) {
            steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let row = i + 2;
                    let before = if s.total || i == 0 {
                        "0".to_owned()
                    } else {
                        format!("C{}", i + 1)
                    };
                    let (formula, value) = f(s, before, format!("C{row}"));
                    (formula, Some(value))
                })
                .unzip()
        };
        let before_of = |i: usize| {
            if i == 0 {
                "0".into()
            } else {
                format!("C{}", i + 1)
            }
        };
        let mut given = Vec::new();
        let mut levels = Vec::new();
        for (i, s) in steps.iter().enumerate() {
            let row = i + 2;
            given.push(match s.value {
                Some(v) => {
                    // A total that was left out is the level before it.
                    let formula = match spec.values.get(i).copied().flatten() {
                        Some(_) => String::new(),
                        None => before_of(i),
                    };
                    made(formula, v, if s.total { &plain } else { &change })
                }
                None => CellValue::Empty,
            });
            let formula = if s.total {
                format!("B{row}")
            } else {
                format!("{}+B{row}", before_of(i))
            };
            levels.push(made(formula, s.to, &plain));
        }

        let mut bars: Vec<Series> = Vec::new();
        let mut add = |name: &str,
                       color: Option<Color>,
                       (formulas, values): (Vec<String>, Vec<Option<f64>>)| {
            bars.push(Series {
                name: name.to_owned(),
                values,
                formulas,
                color,
                hidden: color.is_none(),
                point_colors: if color.is_some() {
                    spec.colors.iter().map(|p| p.map(|p| p.0)).collect()
                } else {
                    Vec::new()
                },
                ..Series::default()
            });
        };
        add(
            "Base",
            None,
            rows(&|s, p, n| (format!("MAX(0,MIN({p},{n}))+MIN(0,MAX({p},{n}))"), s.base())),
        );
        let paint = |i: usize, usual: &str| {
            e.colors
                .get(i)
                .map(|p| p.0)
                .or_else(|| Paint::parse(usual).ok())
        };
        let above = |p: &str, n: &str| format!("MAX(0,{p},{n})-MAX(0,MIN({p},{n}))");
        let below = |p: &str, n: &str| format!("MIN(0,{p},{n})-MIN(0,MAX({p},{n}))");
        for (i, name, usual, wanted) in [(0, "Increase", "good", 1.0), (1, "Decrease", "bad", -1.0)]
        {
            let color = paint(i, usual);
            let fits = move |s: &Step| !s.total && (s.to - s.from) * wanted > 0.0;
            let test = |p: &str, n: &str| {
                if wanted > 0.0 {
                    format!("{n}>{p}")
                } else {
                    format!("{n}<{p}")
                }
            };
            // A bar that crosses zero is two that meet there. Both are always
            // there: a number changed in the workbook may make a bar cross.
            for upper in [true, false] {
                let name = if upper {
                    name.to_owned()
                } else {
                    format!("{name} below zero")
                };
                add(
                    &name,
                    color,
                    rows(&|s, p, n| {
                        // Totals have no step.
                        if s.total {
                            return ("0".into(), 0.0);
                        }
                        let (sum, value) = if upper {
                            (above(&p, &n), s.above())
                        } else {
                            (below(&p, &n), s.below())
                        };
                        let value = if fits(s) { value } else { 0.0 };
                        (format!("IF({},{sum},0)", test(&p, &n)), value)
                    }),
                );
            }
        }
        let color = e
            .colors
            .get(2)
            .or(spec.color.as_ref())
            .map(|p| p.0)
            .or_else(|| Paint::parse("accent1").ok());
        add(
            "Total",
            color,
            rows(&|s, _, n| {
                if s.total {
                    (n, s.to)
                } else {
                    ("0".into(), 0.0)
                }
            }),
        );

        let mut plots = vec![Plot {
            kind: PlotKind::Bar {
                horizontal: false,
                grouping: c::Grouping::Stacked,
                gap_width: e.gap.unwrap_or(40).min(500),
            },
            series: bars,
            secondary: false,
            labels: None,
        }];
        let mut style = self.chart_style(ink);
        style.text.lang.clone_from(&self.lang);
        let labelled = !e.labels.1 && e.labels.0.as_ref().is_none_or(|l| l.value);
        if labelled {
            // The labels hang on a line nobody sees, along the tops.
            let lang = self.lang.clone().unwrap_or_default();
            let (formulas, values) = rows(&|s, p, n| (format!("MAX({p},{n})"), s.high()));
            let point_labels = steps
                .iter()
                .map(|s| PointLabel {
                    text: s.value.map_or(String::new(), |v| {
                        let format = if s.total { &plain } else { &change };
                        kheru_view::number_text(v, format, &lang)
                    }),
                    look: None,
                    ..PointLabel::default()
                })
                .collect();
            plots.push(Plot {
                kind: PlotKind::Line {
                    grouping: c::Grouping::Standard,
                    smooth: false,
                    markers: false,
                },
                series: vec![Series {
                    name: "Labels".into(),
                    values,
                    formulas,
                    hidden: true,
                    labels: Some(DataLabels {
                        position: Some("t"),
                        text: Some(RunProps {
                            bold: Some(true),
                            ..RunProps::default()
                        }),
                        ..DataLabels::default()
                    }),
                    point_labels,
                    label_column: Some(0),
                    ..Series::default()
                }],
                secondary: false,
                labels: None,
            });
        }
        let mut category_axis = self.axis(&e.x_axis, false, true, None, &format!("{path}/x_axis"));
        category_axis.reversed = e.x_axis.reversed;
        let mut value_axis = self.axis(
            &e.y_axis,
            !labelled,
            false,
            Some(&plain),
            &format!("{path}/y_axis"),
        );
        value_axis.log_base = None;
        // With the numbers at the bars there is no need to read them off.
        if labelled && e.y_axis == AxisSpec::default() {
            value_axis.hidden = true;
        }
        Some(Chart {
            title: e.title.clone().filter(|t| !t.trim().is_empty()),
            categories,
            plots,
            legend: None,
            category_axis,
            value_axis,
            secondary_axis: c::Axis::default(),
            plot_area: None,
            source: vec![
                SourceColumn {
                    name: name_of(&spec.name, "Change"),
                    cells: given,
                },
                SourceColumn {
                    name: "Level".into(),
                    cells: levels,
                },
            ],
            style,
        })
    }

    fn funnel(
        &mut self,
        e: &ChartEl,
        categories: Vec<String>,
        frame: Rect,
        ink: Color,
        path: &str,
    ) -> Option<Chart> {
        let spec = &e.series[0];
        let n = categories.len();
        let mut values: Vec<f64> = Vec::new();
        for (i, name) in categories.iter().enumerate() {
            let v = spec.values.get(i).copied().flatten().unwrap_or_else(|| {
                self.warn(
                    &format!("{path}/series/0/values/{i}"),
                    format!("the stage \"{}\" has no value and counts as 0", name),
                    None,
                );
                0.0
            });
            if !(0.0..=1e100).contains(&v) {
                self.error(
                    &format!("{path}/series/0/values/{i}"),
                    "a funnel shows no values below zero",
                    None,
                );
                return None;
            }
            values.push(v);
        }
        let most = values.iter().copied().fold(0.0, f64::max);
        if most <= 0.0 {
            self.error(
                &format!("{path}/series/0/values"),
                "a funnel needs a value above zero",
                None,
            );
            return None;
        }
        // As in a pie, the share takes the place of the value.
        let percent = e.labels.0.as_ref().is_some_and(|l| l.percent);
        let (plain, share_as) = self.number_formats(e, &values, percent, path);
        if percent && values[0] <= 0.0 {
            self.warn(
                &format!("{path}/series/0/values/0"),
                "the labels show shares of the first stage, which is 0: all of them are 0",
                Some("put the largest stage first, or leave \"percent\" out"),
            );
        }
        let unused = usize::from(spec.color.is_none());
        if e.colors.len() > unused {
            self.warn(
                &format!("{path}/colors/{unused}"),
                "a funnel has one colour",
                Some("\"colors\" of the series gives each stage its own"),
            );
        }
        let last = n + 1;
        let color = spec
            .color
            .or(e.colors.first().copied())
            .map(|p| p.0)
            .or_else(|| Paint::parse("accent1").ok())?;
        let labelled = !e.labels.1 && e.labels.0.as_ref().is_none_or(|l| l.value || l.percent);
        let lang = self.lang.clone().unwrap_or_default();
        let shares: Vec<f64> = values
            .iter()
            .map(|v| if values[0] > 0.0 { v / values[0] } else { 0.0 })
            .collect();
        let mut source = vec![SourceColumn {
            name: name_of(&spec.name, "Value"),
            cells: values
                .iter()
                .map(|v| made(String::new(), *v, &plain))
                .collect(),
        }];
        if percent {
            source.push(SourceColumn {
                name: "Share".into(),
                cells: shares
                    .iter()
                    .enumerate()
                    .map(|(i, s)| made(format!("IF(B$2>0,B{}/B$2,0)", i + 2), *s, &share_as))
                    .collect(),
            });
        }

        // A number stands on its bar where it fits, and to the right of it
        // where it does not.
        let mut style = self.chart_style(ink);
        style.text.lang.clone_from(&self.lang);
        let look = |rgb: [u8; 3]| RunProps {
            fill: Some(Fill::Solid(Color::rgb(rgb[0], rgb[1], rgb[2]))),
            bold: Some(true),
            ..RunProps::default()
        };
        let dark = RunProps {
            fill: Some(Fill::Solid(ink)),
            bold: Some(true),
            ..RunProps::default()
        };
        let back = self
            .design
            .rgb(&Color::scheme(kheru_ooxml::color::SchemeColor::Bg1));
        let size = f64::from(style.text.size.unwrap_or(1200)) / 100.0;
        let wide = frame.w * 0.65;
        let (on_bar, beside): (Vec<PointLabel>, Vec<PointLabel>) = (0..n)
            .map(|i| {
                let text = if percent {
                    kheru_view::number_text(shares[i], &share_as, &lang)
                } else {
                    kheru_view::number_text(values[i], &plain, &lang)
                };
                let fill = spec.colors.get(i).copied().flatten().map_or(color, |p| p.0);
                let on = self.design.rgb_over(&fill, back);
                let fits =
                    values[i] / most * wide > (text.chars().count() as f64 + 1.0) * size * 0.6;
                if !fits {
                    let look = Some(dark.clone());
                    return (
                        PointLabel::default(),
                        PointLabel {
                            text,
                            look,
                            ..PointLabel::default()
                        },
                    );
                }
                let light = kheru_ooxml::color::contrast([255; 3], on)
                    >= kheru_ooxml::color::contrast([17, 24, 39], on);
                let look = Some(look(if light { [255; 3] } else { [17, 24, 39] }));
                (
                    PointLabel {
                        text,
                        look,
                        ..PointLabel::default()
                    },
                    PointLabel::default(),
                )
            })
            .unzip();
        let column = labelled.then_some(usize::from(percent));
        let base = Series {
            name: "Base".into(),
            values: values.iter().map(|v| Some((most - v) / 2.0)).collect(),
            formulas: (2..=last)
                .map(|r| format!("(MAX(B$2:B${last})-B{r})/2"))
                .collect(),
            hidden: true,
            ..Series::default()
        };
        // What is left to the right of each bar carries the numbers beside it.
        let rest = Series {
            name: "Rest".into(),
            labels: Some(DataLabels {
                position: Some("inBase"),
                ..DataLabels::default()
            }),
            point_labels: beside,
            label_column: column,
            ..base.clone()
        };
        let spread = rest.point_labels.iter().any(|l| !l.text.is_empty());
        let bars = Series {
            name: "Bar".into(),
            values: values.iter().copied().map(Some).collect(),
            formulas: (2..=last).map(|r| format!("B{r}")).collect(),
            color: Some(color),
            point_colors: spec.colors.iter().map(|p| p.map(|p| p.0)).collect(),
            labels: labelled.then(|| DataLabels {
                position: Some("ctr"),
                // For programs that read no texts from the workbook.
                value: !percent,
                number_format: (!percent).then(|| plain.clone()),
                ..DataLabels::default()
            }),
            point_labels: if labelled { on_bar } else { Vec::new() },
            label_column: column,
            ..Series::default()
        };
        let mut category_axis = self.axis(&e.y_axis, false, false, None, &format!("{path}/y_axis"));
        // The first stage stands at the top.
        category_axis.reversed = !e.y_axis.reversed;
        // Lengths are read from the numbers: the bars do not start at zero.
        let value_axis = c::Axis {
            hidden: true,
            min: Some(0.0),
            max: Some(most),
            ..c::Axis::default()
        };
        Some(Chart {
            title: e.title.clone().filter(|t| !t.trim().is_empty()),
            categories,
            plots: vec![Plot {
                kind: PlotKind::Bar {
                    horizontal: true,
                    grouping: c::Grouping::Stacked,
                    gap_width: e.gap.unwrap_or(12).min(500),
                },
                series: if labelled && spread {
                    vec![base, bars, rest]
                } else {
                    vec![base, bars]
                },
                secondary: false,
                labels: None,
            }],
            legend: None,
            category_axis,
            value_axis,
            secondary_axis: c::Axis::default(),
            source,
            plot_area: None,
            style,
        })
    }
}

pub(crate) fn name_of(given: &str, usual: &str) -> String {
    if given.trim().is_empty() {
        usual.to_owned()
    } else {
        given.to_owned()
    }
}
