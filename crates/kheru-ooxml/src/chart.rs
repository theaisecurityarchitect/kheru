//! Charts that stay editable: the chart part and, embedded next to it, a
//! workbook with the data the chart refers to.

use crate::color::{Color, SchemeColor};
use crate::drawing::{Effects, Fill, Line};
use crate::error::{Error, Result};
use crate::ns;
use crate::opc::Package;
use crate::text::{ParaProps, Paragraph, Run, RunProps, TextBody};
use crate::units::Emu;
use crate::workbook::{self, CellValue, SHEET_NAME, column_name, number};
use crate::xml::XmlWriter;

/// The most series in a chart.
pub const MAX_SERIES: usize = 255;
/// The most points in a series, and the most categories.
pub const MAX_POINTS: usize = 4000;

/// How the series of a plot share the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    /// Side by side (bars) or each on its own (lines, areas).
    Standard,
    /// On top of each other.
    Stacked,
    /// On top of each other, as shares of 100 percent.
    PercentStacked,
}

/// The kind of a plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotKind {
    /// Bars or columns.
    Bar {
        /// Bars run left to right instead of bottom to top.
        horizontal: bool,
        /// How the series share the space.
        grouping: Grouping,
        /// The gap between groups in percent of a bar's width, 0 to 500.
        gap_width: u16,
    },
    /// Lines.
    Line {
        /// How the series share the space.
        grouping: Grouping,
        /// Whether lines are curved.
        smooth: bool,
        /// Whether points carry markers.
        markers: bool,
    },
    /// Filled areas.
    Area {
        /// How the series share the space.
        grouping: Grouping,
    },
    /// A pie. Only the first series is shown by the application.
    Pie,
    /// A ring, with the size of the hole in percent, 10 to 90.
    Doughnut {
        /// The size of the hole in percent.
        hole: u8,
    },
    /// Points by x and y.
    Scatter {
        /// Whether points are connected.
        lines: bool,
        /// Whether lines are curved.
        smooth: bool,
        /// Whether points carry markers.
        markers: bool,
    },
    /// Bubbles by x, y and size.
    Bubble,
    /// A radar (spider) chart.
    Radar {
        /// Whether the shapes are filled.
        filled: bool,
        /// Whether points carry markers.
        markers: bool,
    },
}

impl PlotKind {
    fn uses_xy(self) -> bool {
        matches!(self, Self::Scatter { .. } | Self::Bubble)
    }

    /// Whether it is a pie or a ring.
    pub fn is_round(self) -> bool {
        matches!(self, Self::Pie | Self::Doughnut { .. })
    }

    /// The label positions the format allows for this kind.
    fn label_positions(self) -> &'static [&'static str] {
        match self {
            Self::Bar {
                grouping: Grouping::Standard,
                ..
            } => &["outEnd", "inEnd", "ctr", "inBase"],
            Self::Bar { .. } => &["inEnd", "ctr", "inBase"],
            Self::Line { .. } | Self::Scatter { .. } | Self::Bubble => &["t", "b", "l", "r", "ctr"],
            Self::Pie => &["bestFit", "outEnd", "inEnd", "ctr"],
            Self::Area { .. } | Self::Doughnut { .. } | Self::Radar { .. } => &[],
        }
    }
}

/// Which parts of a point its label shows, and how.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DataLabels {
    /// The value.
    pub value: bool,
    /// The category.
    pub category: bool,
    /// The share of the whole, in pies and rings.
    pub percent: bool,
    /// The name of the series.
    pub series_name: bool,
    /// Where the label sits, for example `outEnd`, `ctr` or `t`. Positions
    /// the kind of plot does not allow are left to the application.
    pub position: Option<&'static str>,
    /// A number format such as `0.0` or `0%`.
    pub number_format: Option<String>,
    /// The character properties.
    pub text: Option<RunProps>,
}

/// One series of data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    /// The name, shown in the legend.
    pub name: String,
    /// The values, one per category; in scatter and bubble plots the y values.
    pub values: Vec<Option<f64>>,
    /// The x values of scatter and bubble plots.
    pub x_values: Vec<Option<f64>>,
    /// The sizes of bubbles.
    pub sizes: Vec<Option<f64>>,
    /// The colour; by default taken from the palette.
    pub color: Option<Color>,
    /// Colours of single points, by position; pies use the palette by default.
    pub point_colors: Vec<Option<Color>>,
    /// The width of the line.
    pub line_width: Option<Emu>,
    /// A preset dash for the line.
    pub dash: Option<&'static str>,
    /// Labels of this series, overriding those of the plot.
    pub labels: Option<DataLabels>,
    /// A trend line: `linear`, `exp`, `log`, `power` or `movingAvg`.
    pub trendline: Option<&'static str>,
    /// Shadow, glow, soft edges and bevels of what the series draws.
    pub effects: Option<Effects>,
    /// Whether the series only holds others in place and is not seen itself.
    pub hidden: bool,
    /// The formulas the values come from in the workbook, one per value;
    /// nothing for plain values.
    pub formulas: Vec<String>,
    /// What single points say, by position, instead of what `labels` says.
    pub point_labels: Vec<PointLabel>,
    /// The column of [`Chart::source`] the texts of `point_labels` stand in,
    /// so that they follow when a number in the workbook is changed.
    pub label_column: Option<usize>,
    /// Whether a line is left out and only its points are drawn.
    pub points_only: bool,
    /// Lines with a cap that reach up or down from the points. Not in plots
    /// by x and y, nor in round ones.
    pub error_bars: Option<ErrorBars>,
}

/// Lines that reach from the points of a series up or down, each with a
/// length of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorBars {
    /// Whether they reach up; otherwise down.
    pub up: bool,
    /// How far, by position.
    pub lengths: Vec<Option<f64>>,
    /// The column of [`Chart::source`] the lengths stand in.
    pub column: usize,
    /// Their colour.
    pub color: Color,
}

/// The label of a single point.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PointLabel {
    /// Its text, as the cell in the workbook shows it. Only used with
    /// [`Series::label_column`].
    pub text: String,
    /// Its character properties, on top of those of the other labels.
    pub look: Option<RunProps>,
    /// Whether it says the name of the series, beside the point: a line that
    /// carries its name at its end needs no legend.
    pub series_name: bool,
    /// Where it stands, if not where the other labels do.
    pub position: Option<&'static str>,
}

/// A column of the workbook that no series shows, but that they are
/// calculated from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SourceColumn {
    /// The name at the top.
    pub name: String,
    /// The cells: numbers with their formulas and formats.
    pub cells: Vec<CellValue>,
}

/// A group of series drawn the same way.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// How the series are drawn.
    pub kind: PlotKind,
    /// The series.
    pub series: Vec<Series>,
    /// Whether the plot uses the secondary value axis.
    pub secondary: bool,
    /// Labels for all series of the plot.
    pub labels: Option<DataLabels>,
}

/// An axis.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Axis {
    /// The title.
    pub title: Option<String>,
    /// The lowest value shown.
    pub min: Option<f64>,
    /// The highest value shown.
    pub max: Option<f64>,
    /// The distance between labelled values.
    pub major_unit: Option<f64>,
    /// A number format such as `#,##0` or `0%`.
    pub number_format: Option<String>,
    /// Whether grid lines are drawn.
    pub gridlines: bool,
    /// Whether the axis is left out.
    pub hidden: bool,
    /// Whether the axis runs the other way.
    pub reversed: bool,
    /// A logarithmic scale with this base, 2 to 1000.
    pub log_base: Option<f64>,
    /// Whether the line of the axis itself is drawn.
    pub line: bool,
}

/// The legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Legend {
    /// Where it sits: `b`, `t`, `l`, `r` or `tr`.
    pub position: &'static str,
    /// Whether it may cover the plot.
    pub overlay: bool,
}

/// How a chart looks, apart from its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartStyle {
    /// The character properties of all text.
    pub text: RunProps,
    /// The character properties of the title, on top of `text`.
    pub title: RunProps,
    /// The grid lines.
    pub grid: Line,
    /// The lines of the axes.
    pub axis: Line,
    /// The colours of the series in order; they repeat when they run out.
    pub palette: Vec<Color>,
    /// The width of lines in line and scatter plots.
    pub line_width: Emu,
    /// The colour between the slices of a pie and around markers.
    pub separator: Color,
}

impl Default for ChartStyle {
    fn default() -> Self {
        let muted = Color::scheme(SchemeColor::Tx1).lighter(0.35);
        Self {
            text: RunProps {
                size: Some(1200),
                fill: Some(Fill::Solid(muted)),
                ..RunProps::default()
            },
            title: RunProps {
                size: Some(1600),
                bold: Some(true),
                fill: Some(Fill::Solid(Color::scheme(SchemeColor::Tx1))),
                ..RunProps::default()
            },
            grid: Line::solid(Color::scheme(SchemeColor::Tx1).lighter(0.85), Emu(9525)),
            axis: Line::solid(Color::scheme(SchemeColor::Tx1).lighter(0.65), Emu(9525)),
            palette: (1..=6)
                .map(|n| Color::scheme(SchemeColor::Accent(n)))
                .collect(),
            line_width: Emu(28_575),
            separator: Color::scheme(SchemeColor::Bg1),
        }
    }
}

/// A chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// The title; none by default.
    pub title: Option<String>,
    /// The categories, shared by all plots that use categories.
    pub categories: Vec<String>,
    /// The plots: one, or several of kinds that go together.
    pub plots: Vec<Plot>,
    /// The legend; none by default.
    pub legend: Option<Legend>,
    /// The category axis; in scatter and bubble plots the x axis.
    pub category_axis: Axis,
    /// The value axis.
    pub value_axis: Axis,
    /// The value axis of plots marked `secondary`.
    pub secondary_axis: Axis,
    /// Columns of the workbook the series are calculated from. They stand
    /// after the categories, before the series.
    pub source: Vec<SourceColumn>,
    /// The part of the chart its plot and axes take, if not all that is left:
    /// left, top, width and height, each as a share of the chart from 0 to 1.
    pub plot_area: Option<[f64; 4]>,
    /// The look.
    pub style: ChartStyle,
}

impl Chart {
    /// A chart with one plot and the usual axes: grid lines for values, a
    /// line under the categories.
    pub fn new(kind: PlotKind, categories: Vec<String>, series: Vec<Series>) -> Self {
        Self {
            title: None,
            categories,
            plots: vec![Plot {
                kind,
                series,
                secondary: false,
                labels: None,
            }],
            legend: None,
            category_axis: Axis {
                line: true,
                gridlines: kind.uses_xy(),
                ..Axis::default()
            },
            value_axis: Axis {
                gridlines: true,
                ..Axis::default()
            },
            secondary_axis: Axis::default(),
            source: Vec::new(),
            plot_area: None,
            style: ChartStyle::default(),
        }
    }
}

const AX_CAT: u32 = 111_111_111;
const AX_VAL: u32 = 222_222_222;
const AX_CAT2: u32 = 333_333_333;
const AX_VAL2: u32 = 444_444_444;

/// Where the data of one series sits in the sheet.
struct Columns {
    name: usize,
    x: Option<usize>,
    y: usize,
    size: Option<usize>,
}

fn range(col: usize, rows: usize) -> String {
    let c = column_name(col);
    format!("{SHEET_NAME}!${c}$2:${c}${}", rows.max(1) + 1)
}

fn cell_ref(col: usize) -> String {
    format!("{SHEET_NAME}!${}$1", column_name(col))
}

fn write_str_ref(w: &mut XmlWriter, formula: &str, values: &[String]) {
    w.start("c:strRef");
    w.text_elem("c:f", formula);
    w.start("c:strCache");
    w.val("c:ptCount", values.len());
    for (i, v) in values.iter().enumerate() {
        w.start("c:pt").attr("idx", i);
        w.text_elem("c:v", v);
        w.end();
    }
    w.end();
    w.end();
}

fn write_num_ref(
    w: &mut XmlWriter,
    tag: &str,
    formula: &str,
    values: &[Option<f64>],
    count: usize,
) {
    w.start(tag);
    w.start("c:numRef");
    w.text_elem("c:f", formula);
    w.start("c:numCache");
    w.text_elem("c:formatCode", "General");
    w.val("c:ptCount", count);
    for (i, v) in values.iter().enumerate().take(count) {
        if let Some(v) = v.filter(|v| v.is_finite()) {
            w.start("c:pt").attr("idx", i);
            w.text_elem("c:v", &number(v));
            w.end();
        }
    }
    w.end();
    w.end();
    w.end();
}

fn text_props(w: &mut XmlWriter, props: &RunProps) {
    TextBody {
        paragraphs: vec![Paragraph {
            props: ParaProps {
                default_run: Some(props.clone()),
                ..ParaProps::default()
            },
            runs: Vec::new(),
            end: Some(RunProps::default()),
        }],
        ..TextBody::default()
    }
    .write(w, "c:txPr");
}

/// `over` on top of `base`: what `over` sets wins.
fn merged(base: &RunProps, over: &RunProps) -> RunProps {
    RunProps {
        size: over.size.or(base.size),
        bold: over.bold.or(base.bold),
        italic: over.italic.or(base.italic),
        fill: over.fill.clone().or_else(|| base.fill.clone()),
        latin: over.latin.clone().or_else(|| base.latin.clone()),
        east_asian: over.east_asian.clone().or_else(|| base.east_asian.clone()),
        complex: over.complex.clone().or_else(|| base.complex.clone()),
        lang: over.lang.clone().or_else(|| base.lang.clone()),
        ..over.clone()
    }
}

fn write_title(w: &mut XmlWriter, text: &str, props: &RunProps) {
    w.start("c:title");
    w.start("c:tx");
    TextBody {
        paragraphs: vec![Paragraph {
            props: ParaProps {
                default_run: Some(props.clone()),
                ..ParaProps::default()
            },
            runs: vec![Run::Text(props.clone(), text.to_owned())],
            end: None,
        }],
        ..TextBody::default()
    }
    .write(w, "c:rich");
    w.end();
    w.val("c:overlay", 0);
    w.end();
}

fn no_fill_props(w: &mut XmlWriter) {
    w.start("c:spPr");
    Fill::None.write(w);
    Line::none().write(w, "a:ln");
    w.end();
}

const NS_C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";

fn write_labels(w: &mut XmlWriter, labels: &DataLabels, kind: PlotKind, style: &ChartStyle) {
    w.start("c:dLbls");
    label_parts(w, labels, None, kind, style, (false, false));
    if kind.is_round() {
        w.val("c:showLeaderLines", 1);
    }
    w.end();
}

/// What all labels and the label of a single point have in common. With
/// `cells` the text comes from the workbook. A single point still says that
/// it shows its value where the text is that value: Keynote reads no texts
/// from the workbook and writes the value then.
fn label_parts(
    w: &mut XmlWriter,
    labels: &DataLabels,
    own: Option<&RunProps>,
    kind: PlotKind,
    style: &ChartStyle,
    (cells, point): (bool, bool),
) {
    if let Some(f) = &labels.number_format {
        w.start("c:numFmt")
            .attr("formatCode", f)
            .attr("sourceLinked", 0)
            .end();
    }
    no_fill_props(w);
    let mut props = style.text.clone();
    for over in [labels.text.as_ref(), own].into_iter().flatten() {
        props = merged(&props, over);
    }
    text_props(w, &props);
    if let Some(pos) = labels
        .position
        .filter(|p| kind.label_positions().contains(p))
    {
        w.val("c:dLblPos", pos);
    }
    w.val("c:showLegendKey", 0);
    w.val("c:showVal", u8::from(labels.value && (!cells || point)));
    w.val("c:showCatName", u8::from(labels.category && !cells));
    w.val("c:showSerName", u8::from(labels.series_name && !cells));
    w.val("c:showPercent", u8::from(labels.percent && !cells));
    w.val("c:showBubbleSize", 0);
}

/// Labels that differ from point to point, or whose texts are cells of the
/// workbook.
fn write_point_labels(
    w: &mut XmlWriter,
    s: &Series,
    index: usize,
    kind: PlotKind,
    style: &ChartStyle,
) {
    let usual = DataLabels::default();
    let labels = s.labels.as_ref().unwrap_or(&usual);
    let cells = s.label_column.is_some();
    let marked = |w: &mut XmlWriter, table: bool| {
        w.start("c:extLst");
        w.start("c:ext")
            .attr("uri", "{CE6537A1-D6FC-4f65-9D91-7224C49458BB}")
            .attr("xmlns:c15", NS_C15);
        if table {
            w.start("c15:dlblFieldTable").end();
        }
        w.start("c15:showDataLabelsRange").attr("val", 1).end();
        w.end();
        w.end();
    };
    w.start("c:dLbls");
    for (i, label) in s.point_labels.iter().enumerate().take(MAX_POINTS) {
        if cells && label.text.is_empty() {
            w.start("c:dLbl");
            w.val("c:idx", i);
            w.val("c:delete", 1);
            w.end();
            continue;
        }
        if !cells && label.look.is_none() && !label.series_name && label.position.is_none() {
            continue;
        }
        w.start("c:dLbl");
        w.val("c:idx", i);
        if cells {
            let mut props = style.text.clone();
            for over in [labels.text.as_ref(), label.look.as_ref()]
                .into_iter()
                .flatten()
            {
                props = merged(&props, over);
            }
            w.start("c:tx").start("c:rich");
            w.start("a:bodyPr").end();
            w.start("a:lstStyle").end();
            w.start("a:p");
            w.start("a:fld")
                .attr(
                    "id",
                    format_args!("{{4B484552-0000-4000-8{:03X}-{i:012X}}}", index & 0xFFF),
                )
                .attr("type", "CELLRANGE");
            props.write(w, "a:rPr");
            w.start("a:pPr").end();
            w.text_elem("a:t", &label.text);
            w.end();
            w.end();
            w.end().end();
        }
        let named = DataLabels {
            series_name: true,
            position: Some("r"),
            ..labels.clone()
        };
        let placed = DataLabels {
            position: label.position.or(labels.position),
            ..labels.clone()
        };
        let labels = if label.series_name { &named } else { &placed };
        label_parts(w, labels, label.look.as_ref(), kind, style, (cells, true));
        if cells {
            marked(w, true);
        }
        w.end();
    }
    label_parts(w, labels, None, kind, style, (cells, false));
    if kind.is_round() {
        w.val("c:showLeaderLines", 1);
    }
    if cells {
        marked(w, false);
    }
    w.end();
}

fn write_marker(w: &mut XmlWriter, on: bool, color: &Color, style: &ChartStyle) {
    w.start("c:marker");
    if on {
        w.val("c:symbol", "circle");
        w.val("c:size", 7);
        w.start("c:spPr");
        color.write_solid(w);
        Line::solid(style.separator, Emu(12_700)).write(w, "a:ln");
        w.end();
    } else {
        w.val("c:symbol", "none");
    }
    w.end();
}

fn write_effects(w: &mut XmlWriter, s: &Series) {
    if let Some(e) = &s.effects {
        e.write(w);
    }
}

fn line_props(w: &mut XmlWriter, s: &Series, color: &Color, style: &ChartStyle, visible: bool) {
    w.start("c:spPr");
    if visible {
        Line {
            width: Some(s.line_width.unwrap_or(style.line_width)),
            fill: Some(Fill::Solid(*color)),
            dash: s.dash,
            cap: Some("rnd"),
            join: Some("round"),
            ..Line::default()
        }
        .write(w, "a:ln");
    } else {
        Line::none().write(w, "a:ln");
    }
    write_effects(w, s);
    w.end();
}

fn area_props(w: &mut XmlWriter, s: &Series, color: &Color, outline: Option<Line>) {
    w.start("c:spPr");
    color.write_solid(w);
    outline.unwrap_or_else(Line::none).write(w, "a:ln");
    write_effects(w, s);
    w.end();
}

fn write_series(
    w: &mut XmlWriter,
    chart: &Chart,
    plot: &Plot,
    s: &Series,
    index: usize,
    cols: &Columns,
) {
    let style = &chart.style;
    let kind = plot.kind;
    let palette = |i: usize| -> Color {
        style
            .palette
            .get(i % style.palette.len().max(1))
            .copied()
            .unwrap_or(Color::scheme(SchemeColor::Accent(1)))
    };
    let color = s.color.unwrap_or_else(|| palette(index));
    let points = if kind.uses_xy() {
        s.values.len().max(s.x_values.len())
    } else {
        chart.categories.len().max(s.values.len())
    };

    w.start("c:ser");
    w.val("c:idx", index);
    w.val("c:order", index);
    w.start("c:tx");
    write_str_ref(w, &cell_ref(cols.name), std::slice::from_ref(&s.name));
    w.end();

    match kind {
        _ if s.hidden => {
            no_fill_props(w);
            match kind {
                PlotKind::Bar { .. } | PlotKind::Bubble => {
                    w.val("c:invertIfNegative", 0);
                }
                PlotKind::Line { .. } | PlotKind::Scatter { .. } | PlotKind::Radar { .. } => {
                    write_marker(w, false, &color, style);
                }
                PlotKind::Area { .. } | PlotKind::Pie | PlotKind::Doughnut { .. } => {}
            }
        }
        PlotKind::Bar { .. } => {
            area_props(w, s, &color, None);
            w.val("c:invertIfNegative", 0);
        }
        PlotKind::Area { .. } => area_props(w, s, &color, None),
        PlotKind::Pie | PlotKind::Doughnut { .. } => {
            area_props(
                w,
                s,
                &color,
                Some(Line::solid(style.separator, Emu(19_050))),
            );
        }
        PlotKind::Bubble => {
            area_props(w, s, &color.with_alpha(0.75), None);
            w.val("c:invertIfNegative", 0);
        }
        PlotKind::Line { markers, .. } => {
            line_props(w, s, &color, style, !s.points_only);
            write_marker(w, markers || s.points_only, &color, style);
        }
        PlotKind::Scatter { lines, markers, .. } => {
            line_props(w, s, &color, style, lines);
            write_marker(w, markers, &color, style);
        }
        PlotKind::Radar { filled, markers } => {
            if filled {
                w.start("c:spPr");
                color.with_alpha(0.35).write_solid(w);
                Line {
                    dash: s.dash,
                    ..Line::solid(color, s.line_width.unwrap_or(style.line_width))
                }
                .write(w, "a:ln");
                write_effects(w, s);
                w.end();
            } else {
                line_props(w, s, &color, style, true);
            }
            write_marker(w, markers && !filled, &color, style);
        }
    }

    // Single points: every slice of a pie has its own colour.
    let per_point = kind.is_round();
    for i in 0..points.min(MAX_POINTS) {
        let own = s.point_colors.get(i).copied().flatten();
        let c = match (own, per_point) {
            (Some(c), _) => c,
            (None, true) => palette(i),
            (None, false) => continue,
        };
        w.start("c:dPt");
        w.val("c:idx", i);
        match kind {
            PlotKind::Bar { .. } | PlotKind::Bubble => {
                w.val("c:invertIfNegative", 0);
                w.val("c:bubble3D", 0);
                area_props(w, s, &c, None);
            }
            PlotKind::Line { .. } | PlotKind::Scatter { .. } | PlotKind::Radar { .. } => {
                write_marker(w, true, &c, style);
                w.val("c:bubble3D", 0);
            }
            PlotKind::Pie | PlotKind::Doughnut { .. } => {
                w.val("c:bubble3D", 0);
                area_props(w, s, &c, Some(Line::solid(style.separator, Emu(19_050))));
            }
            PlotKind::Area { .. } => {
                w.val("c:bubble3D", 0);
                area_props(w, s, &c, None);
            }
        }
        w.end();
    }

    if s.label_column.is_some()
        || s.point_labels
            .iter()
            .any(|l| l.look.is_some() || l.series_name || l.position.is_some())
    {
        write_point_labels(w, s, index, kind, style);
    } else if let Some(labels) = &s.labels {
        write_labels(w, labels, kind, style);
    }
    if let Some(t) = s.trendline.filter(|_| {
        !kind.is_round() && !matches!(kind, PlotKind::Radar { .. })
            && !matches!(
                kind,
                PlotKind::Bar { grouping, .. } | PlotKind::Line { grouping, .. } | PlotKind::Area { grouping }
                    if grouping != Grouping::Standard
            )
    }) {
        w.start("c:trendline");
        w.start("c:spPr");
        Line {
            width: Some(Emu(19_050)),
            fill: Some(Fill::Solid(color)),
            dash: Some("sysDash"),
            cap: Some("rnd"),
            ..Line::default()
        }
        .write(w, "a:ln");
        w.end();
        w.val("c:trendlineType", t);
        if t == "movingAvg" {
            w.val("c:period", 2);
        }
        w.val("c:dispRSqr", 0);
        w.val("c:dispEq", 0);
        w.end();
    }
    if let Some(bars) = s.error_bars.as_ref().filter(|_| {
        matches!(
            kind,
            PlotKind::Bar { .. } | PlotKind::Line { .. } | PlotKind::Area { .. }
        )
    }) {
        let at = range(bars.column + 1, points);
        w.start("c:errBars");
        w.val("c:errDir", "y");
        w.val("c:errBarType", if bars.up { "plus" } else { "minus" });
        w.val("c:errValType", "cust");
        w.val("c:noEndCap", 0);
        let tag = if bars.up { "c:plus" } else { "c:minus" };
        write_num_ref(w, tag, &at, &bars.lengths, points);
        w.start("c:spPr");
        Line::solid(bars.color, Emu(15_875)).write(w, "a:ln");
        w.end();
        w.end();
    }

    if kind.uses_xy() {
        if let Some(x) = cols.x {
            write_num_ref(w, "c:xVal", &range(x, points), &s.x_values, points);
        }
        write_num_ref(w, "c:yVal", &range(cols.y, points), &s.values, points);
        match kind {
            PlotKind::Scatter { smooth, .. } => {
                w.val("c:smooth", u8::from(smooth));
            }
            _ => {
                if let Some(size) = cols.size {
                    write_num_ref(w, "c:bubbleSize", &range(size, points), &s.sizes, points);
                }
                w.val("c:bubble3D", 0);
            }
        }
    } else {
        w.start("c:cat");
        write_str_ref(w, &range(0, chart.categories.len()), &chart.categories);
        w.end();
        write_num_ref(w, "c:val", &range(cols.y, points), &s.values, points);
        if let PlotKind::Line { smooth, .. } = kind {
            w.val("c:smooth", u8::from(smooth));
        }
        if let Some(column) = s.label_column {
            let texts = &s.point_labels;
            w.start("c:extLst");
            w.start("c:ext")
                .attr("uri", "{02D57815-91ED-43cb-92C2-25804820EDAC}")
                .attr("xmlns:c15", NS_C15);
            w.start("c15:datalabelsRange");
            w.text_elem("c15:f", &range(column + 1, points));
            w.start("c15:dlblRangeCache");
            w.val("c:ptCount", texts.len());
            for (i, t) in texts.iter().enumerate() {
                if !t.text.is_empty() {
                    w.start("c:pt").attr("idx", i);
                    w.text_elem("c:v", &t.text);
                    w.end();
                }
            }
            w.end();
            w.end();
            w.end();
            w.end();
        }
    }
    w.end();
}

fn grouping_name(kind: PlotKind, g: Grouping) -> &'static str {
    match (g, kind) {
        (Grouping::Standard, PlotKind::Bar { .. }) => "clustered",
        (Grouping::Standard, _) => "standard",
        (Grouping::Stacked, _) => "stacked",
        (Grouping::PercentStacked, _) => "percentStacked",
    }
}

fn write_plot(w: &mut XmlWriter, chart: &Chart, plot: &Plot, first_index: usize, cols: &[Columns]) {
    let kind = plot.kind;
    let tag = match kind {
        PlotKind::Bar { .. } => "c:barChart",
        PlotKind::Line { .. } => "c:lineChart",
        PlotKind::Area { .. } => "c:areaChart",
        PlotKind::Pie => "c:pieChart",
        PlotKind::Doughnut { .. } => "c:doughnutChart",
        PlotKind::Scatter { .. } => "c:scatterChart",
        PlotKind::Bubble => "c:bubbleChart",
        PlotKind::Radar { .. } => "c:radarChart",
    };
    w.start(tag);
    match kind {
        PlotKind::Bar {
            horizontal,
            grouping,
            ..
        } => {
            w.val("c:barDir", if horizontal { "bar" } else { "col" });
            w.val("c:grouping", grouping_name(kind, grouping));
        }
        PlotKind::Line { grouping, .. } | PlotKind::Area { grouping } => {
            w.val("c:grouping", grouping_name(kind, grouping));
        }
        PlotKind::Scatter { smooth, .. } => {
            w.val(
                "c:scatterStyle",
                if smooth { "smoothMarker" } else { "lineMarker" },
            );
        }
        PlotKind::Radar { filled, markers } => {
            w.val(
                "c:radarStyle",
                if filled {
                    "filled"
                } else if markers {
                    "marker"
                } else {
                    "standard"
                },
            );
        }
        PlotKind::Pie | PlotKind::Doughnut { .. } | PlotKind::Bubble => {}
    }
    w.val("c:varyColors", u8::from(kind.is_round()));
    for (i, s) in plot.series.iter().enumerate() {
        write_series(w, chart, plot, s, first_index + i, &cols[first_index + i]);
    }
    if let Some(labels) = &plot.labels {
        write_labels(w, labels, kind, &chart.style);
    }
    match kind {
        PlotKind::Bar {
            grouping,
            gap_width,
            ..
        } => {
            w.val("c:gapWidth", gap_width.min(500));
            if grouping != Grouping::Standard {
                w.val("c:overlap", 100);
            }
        }
        PlotKind::Line { markers, .. } => {
            w.val("c:marker", u8::from(markers));
        }
        PlotKind::Pie => {
            w.val("c:firstSliceAng", 0);
        }
        PlotKind::Doughnut { hole } => {
            w.val("c:firstSliceAng", 0);
            w.val("c:holeSize", hole.clamp(10, 90));
        }
        PlotKind::Bubble => {
            w.val("c:bubbleScale", 100);
            w.val("c:showNegBubbles", 0);
        }
        PlotKind::Area { .. } | PlotKind::Scatter { .. } | PlotKind::Radar { .. } => {}
    }
    if !kind.is_round() {
        let (a, b) = if plot.secondary {
            (AX_CAT2, AX_VAL2)
        } else {
            (AX_CAT, AX_VAL)
        };
        w.val("c:axId", a);
        w.val("c:axId", b);
    }
    w.end();
}

struct AxisSpec<'a> {
    tag: &'static str,
    id: u32,
    cross: u32,
    position: &'static str,
    axis: &'a Axis,
    /// Crosses the other axis at its far end, as a secondary axis does.
    far: bool,
    /// The axis it crosses runs the other way, so its ends have changed sides.
    turned: bool,
    /// Whether there is a second value axis. PowerPoint then measures the
    /// bars of a value axis that is taken away by the other one, so that it
    /// is only made invisible.
    partnered: bool,
    /// A hidden helper that only exists so a secondary value axis has a partner.
    helper: bool,
    cross_between: Option<&'static str>,
    default_format: Option<&'static str>,
}

fn write_axis(w: &mut XmlWriter, spec: &AxisSpec, style: &ChartStyle) {
    let axis = spec.axis;
    w.start(spec.tag);
    w.val("c:axId", spec.id);
    w.start("c:scaling");
    if let Some(base) = axis
        .log_base
        .filter(|b| b.is_finite() && (2.0..=1000.0).contains(b))
    {
        w.val("c:logBase", number(base));
    }
    w.val(
        "c:orientation",
        if axis.reversed { "maxMin" } else { "minMax" },
    );
    let (min, max) = (
        axis.min.filter(|v| v.is_finite()),
        axis.max.filter(|v| v.is_finite()),
    );
    // A range that is empty or upside down is left to the application.
    let sane = !matches!((min, max), (Some(a), Some(b)) if a >= b);
    if let Some(v) = max.filter(|_| sane) {
        w.val("c:max", number(v));
    }
    if let Some(v) = min.filter(|_| sane) {
        w.val("c:min", number(v));
    }
    w.end();
    let unseen = axis.hidden && spec.partnered && !spec.helper;
    w.val("c:delete", u8::from(axis.hidden && !unseen || spec.helper));
    w.val("c:axPos", spec.position);
    if axis.gridlines && !spec.helper {
        w.start("c:majorGridlines");
        w.start("c:spPr");
        style.grid.write(w, "a:ln");
        w.end();
        w.end();
    }
    if let Some(title) = axis.title.as_deref().filter(|_| !spec.helper) {
        write_title(
            w,
            title,
            &RunProps {
                bold: Some(false),
                ..style.text.clone()
            },
        );
    }
    match (&axis.number_format, spec.default_format) {
        (Some(f), _) => {
            w.start("c:numFmt")
                .attr("formatCode", f)
                .attr("sourceLinked", 0)
                .end();
        }
        (None, Some(f)) => {
            w.start("c:numFmt")
                .attr("formatCode", f)
                .attr("sourceLinked", 0)
                .end();
        }
        (None, None) => {}
    }
    w.val("c:majorTickMark", "none");
    w.val("c:minorTickMark", "none");
    // Names stand at the edge, not within the columns of losses.
    // "Low" is the side of the first category, wherever that is.
    let labels = match (spec.far, spec.turned) {
        _ if unseen => "none",
        (true, _) => "nextTo",
        (false, false) => "low",
        (false, true) => "high",
    };
    w.val("c:tickLblPos", labels);
    w.start("c:spPr");
    Fill::None.write(w);
    if axis.line && !unseen {
        style.axis.write(w, "a:ln");
    } else {
        Line::none().write(w, "a:ln");
    }
    w.end();
    text_props(w, &style.text);
    w.val("c:crossAx", spec.cross);
    let crosses = if spec.far == spec.turned {
        "autoZero"
    } else {
        "max"
    };
    w.val("c:crosses", crosses);
    if spec.tag == "c:catAx" {
        w.val("c:auto", 1);
        w.val("c:lblAlgn", "ctr");
        w.val("c:lblOffset", 100);
        w.val("c:noMultiLvlLbl", 0);
    } else {
        if let Some(cb) = spec.cross_between {
            w.val("c:crossBetween", cb);
        }
        if let Some(u) = axis.major_unit.filter(|u| u.is_finite() && *u > 0.0) {
            w.val("c:majorUnit", number(u));
        }
    }
    w.end();
}

impl Chart {
    /// Says whether the chart can be written, and if not, why. Writing a
    /// chart checks it too; this is for telling the author earlier.
    pub fn check(&self) -> Result<()> {
        let bad = |m: &str| Err(Error::Invalid(m.to_owned()));
        if self.plots.is_empty() {
            return bad("a chart needs at least one plot");
        }
        if self
            .plot_area
            .is_some_and(|a| a.iter().any(|v| !v.is_finite()))
        {
            return bad("the area of a plot must be given in numbers");
        }
        let series: usize = self.plots.iter().map(|p| p.series.len()).sum();
        if series == 0 {
            return bad("a chart needs at least one series");
        }
        if series > MAX_SERIES {
            return Err(Error::Limit {
                what: "series in a chart",
                limit: MAX_SERIES as u64,
            });
        }
        let longest = self
            .plots
            .iter()
            .flat_map(|p| &p.series)
            .map(|s| s.values.len().max(s.x_values.len()).max(s.sizes.len()))
            .max()
            .unwrap_or(0)
            .max(self.categories.len());
        if longest > MAX_POINTS {
            return Err(Error::Limit {
                what: "points in a series of a chart",
                limit: MAX_POINTS as u64,
            });
        }
        let xy = self.plots.iter().filter(|p| p.kind.uses_xy()).count();
        let round = self.plots.iter().filter(|p| p.kind.is_round()).count();
        let radar = self
            .plots
            .iter()
            .filter(|p| matches!(p.kind, PlotKind::Radar { .. }))
            .count();
        if self.plots.len() > 1 && (round > 0 || radar > 0) {
            return bad("pie, doughnut and radar plots cannot be combined with other plots");
        }
        if xy > 0 && xy != self.plots.len() {
            return bad("scatter and bubble plots cannot be combined with plots over categories");
        }
        if self
            .plots
            .iter()
            .filter(|p| matches!(p.kind, PlotKind::Bubble))
            .count()
            > 0
            && self.plots.len() > 1
        {
            return bad("a bubble plot cannot be combined with other plots");
        }
        if self.plots.len() > 4 {
            return bad("a chart can combine at most four plots");
        }
        if !self.plots.iter().any(|p| !p.secondary) {
            return bad("a chart needs a plot on the primary axis");
        }
        let horizontal = |p: &Plot| {
            matches!(
                p.kind,
                PlotKind::Bar {
                    horizontal: true,
                    ..
                }
            )
        };
        if self.plots.len() > 1 && self.plots.iter().any(horizontal) {
            return bad("horizontal bars cannot be combined with other plots");
        }
        Ok(())
    }

    /// Lays the data out in a sheet and notes where each series sits.
    fn sheet(&self) -> (Vec<Vec<CellValue>>, Vec<Columns>) {
        let xy = self.plots.iter().all(|p| p.kind.uses_xy());
        let mut header: Vec<CellValue> = Vec::new();
        let mut columns: Vec<Vec<CellValue>> = Vec::new();
        if !xy {
            header.push(CellValue::Empty);
            columns.push(
                self.categories
                    .iter()
                    .map(|c| CellValue::Text(c.clone()))
                    .collect(),
            );
        }
        for column in &self.source {
            header.push(CellValue::Text(column.name.clone()));
            columns.push(column.cells.clone());
        }
        let nums = |v: &[Option<f64>]| -> Vec<CellValue> {
            v.iter()
                .map(|v| v.map_or(CellValue::Empty, CellValue::Number))
                .collect()
        };
        let mut cols = Vec::new();
        for plot in &self.plots {
            for s in &plot.series {
                let mut at = Columns {
                    name: 0,
                    x: None,
                    y: 0,
                    size: None,
                };
                if plot.kind.uses_xy() {
                    at.x = Some(columns.len());
                    header.push(CellValue::Text("X".into()));
                    columns.push(nums(&s.x_values));
                }
                at.y = columns.len();
                at.name = at.y;
                header.push(CellValue::Text(s.name.clone()));
                columns.push(if s.formulas.is_empty() {
                    nums(&s.values)
                } else {
                    s.values
                        .iter()
                        .enumerate()
                        .map(|(i, v)| CellValue::Made {
                            formula: s.formulas.get(i).cloned(),
                            value: v.unwrap_or(f64::NAN),
                            format: String::new(),
                        })
                        .collect()
                });
                if matches!(plot.kind, PlotKind::Bubble) {
                    at.size = Some(columns.len());
                    header.push(CellValue::Text("Size".into()));
                    columns.push(nums(&s.sizes));
                }
                cols.push(at);
            }
        }
        let height = columns.iter().map(Vec::len).max().unwrap_or(0);
        let mut rows = vec![header];
        for r in 0..height {
            rows.push(
                columns
                    .iter()
                    .map(|c| c.get(r).cloned().unwrap_or(CellValue::Empty))
                    .collect(),
            );
        }
        (rows, cols)
    }

    /// The XML of the chart part and the embedded workbook. `data_rel_id` is
    /// the relationship from the chart part to the workbook.
    pub fn to_parts(&self, data_rel_id: &str) -> Result<(String, Vec<u8>)> {
        self.check()?;
        let (rows, cols) = self.sheet();
        let style = &self.style;
        let first = self.plots[0].kind;

        let mut w = XmlWriter::document();
        w.start("c:chartSpace")
            .attr("xmlns:c", ns::C)
            .attr("xmlns:a", ns::A)
            .attr("xmlns:r", ns::R);
        w.val("c:date1904", 0);
        // The language of the chart's text, where the look names one.
        if let Some(lang) = &style.text.lang {
            w.val("c:lang", lang);
        }
        w.val("c:roundedCorners", 0);
        w.start("c:chart");
        if let Some(title) = &self.title {
            write_title(&mut w, title, &merged(&style.text, &style.title));
        }
        w.val("c:autoTitleDeleted", u8::from(self.title.is_none()));
        w.start("c:plotArea");
        w.start("c:layout");
        if let Some(area) = self.plot_area {
            w.start("c:manualLayout");
            w.val("c:layoutTarget", "outer");
            w.val("c:xMode", "edge");
            w.val("c:yMode", "edge");
            for (name, share) in ["c:x", "c:y", "c:w", "c:h"].into_iter().zip(area) {
                w.val(name, (share.clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0);
            }
            w.end();
        }
        w.end();
        let mut index = 0;
        for plot in &self.plots {
            write_plot(&mut w, self, plot, index, &cols);
            index += plot.series.len();
        }

        if !first.is_round() {
            let horizontal = matches!(
                first,
                PlotKind::Bar {
                    horizontal: true,
                    ..
                }
            );
            // Shares of a hundred are shares on whichever axis they stand.
            let shares = |secondary: bool| {
                let percent = self.plots.iter().any(|p| {
                    p.secondary == secondary
                        && matches!(
                            p.kind,
                            PlotKind::Bar {
                                grouping: Grouping::PercentStacked,
                                ..
                            } | PlotKind::Line {
                                grouping: Grouping::PercentStacked,
                                ..
                            } | PlotKind::Area {
                                grouping: Grouping::PercentStacked
                            }
                        )
                });
                percent.then_some("0%")
            };
            let between = if self
                .plots
                .iter()
                .all(|p| matches!(p.kind, PlotKind::Area { .. }) || p.kind.uses_xy())
            {
                "midCat"
            } else {
                "between"
            };
            let xy = first.uses_xy();
            // The axis of a radar starts at the centre, whichever way round.
            let turned = self.category_axis.reversed && !matches!(first, PlotKind::Radar { .. });
            let partnered = self.plots.iter().any(|p| p.secondary);
            write_axis(
                &mut w,
                &AxisSpec {
                    tag: if xy { "c:valAx" } else { "c:catAx" },
                    id: AX_CAT,
                    cross: AX_VAL,
                    position: if horizontal { "l" } else { "b" },
                    axis: &self.category_axis,
                    far: false,
                    // Names follow the zero line when the values are reversed.
                    turned: false,
                    helper: false,
                    partnered,
                    cross_between: xy.then_some("midCat"),
                    default_format: None,
                },
                style,
            );
            write_axis(
                &mut w,
                &AxisSpec {
                    tag: "c:valAx",
                    id: AX_VAL,
                    cross: AX_CAT,
                    position: if horizontal { "b" } else { "l" },
                    axis: &self.value_axis,
                    far: false,
                    turned,
                    helper: false,
                    partnered,
                    cross_between: Some(between),
                    default_format: shares(false),
                },
                style,
            );
            if partnered {
                write_axis(
                    &mut w,
                    &AxisSpec {
                        tag: if xy { "c:valAx" } else { "c:catAx" },
                        id: AX_CAT2,
                        cross: AX_VAL2,
                        position: "b",
                        axis: &self.category_axis,
                        far: false,
                        turned: false,
                        helper: true,
                        partnered,
                        cross_between: xy.then_some("midCat"),
                        default_format: None,
                    },
                    style,
                );
                write_axis(
                    &mut w,
                    &AxisSpec {
                        tag: "c:valAx",
                        id: AX_VAL2,
                        cross: AX_CAT2,
                        position: "r",
                        axis: &self.secondary_axis,
                        far: true,
                        turned,
                        helper: false,
                        partnered,
                        cross_between: Some(between),
                        default_format: shares(true),
                    },
                    style,
                );
            }
        }
        no_fill_props(&mut w);
        w.end();
        if let Some(legend) = &self.legend {
            w.start("c:legend");
            w.val("c:legendPos", legend.position);
            w.val("c:overlay", u8::from(legend.overlay));
            text_props(&mut w, &style.text);
            w.end();
        }
        w.val("c:plotVisOnly", 1);
        w.val("c:dispBlanksAs", "gap");
        w.end();
        no_fill_props(&mut w);
        text_props(&mut w, &style.text);
        w.start("c:externalData").attr("r:id", data_rel_id);
        w.val("c:autoUpdate", 0);
        w.end();
        Ok((w.finish(), workbook::write(&rows)?))
    }

    /// Adds the chart and its workbook to a package, under `{dir}/charts`
    /// and `{dir}/embeddings`, and returns the name of the chart part.
    /// `dir` is the folder of the main part, such as `/ppt` or `/word`.
    pub fn add_to(&self, pkg: &mut Package, dir: &str) -> Result<String> {
        let chart_name = pkg.free_name(&format!("{dir}/charts/chart"), ".xml");
        let book_name = pkg.free_name(&format!("{dir}/embeddings/Microsoft_Excel_Sheet"), ".xlsx");
        // The chart part is new, so its first relationship gets this identifier.
        let (xml, book) = self.to_parts("rId1")?;
        pkg.put_xml(&chart_name, ns::ct::CHART, xml)?;
        pkg.put(&book_name, ns::ct::XLSX, book)?;
        let id = pkg.relate(&chart_name, ns::rel::PACKAGE, &book_name);
        debug_assert_eq!(id, "rId1");
        Ok(chart_name)
    }
}

/// The URI that marks a chart inside `a:graphicData`.
pub const GRAPHIC_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// Writes the `c:chart` element that refers to a chart part from inside
/// `a:graphicData`.
pub fn write_reference(w: &mut XmlWriter, rel_id: &str) {
    w.start("c:chart")
        .attr("xmlns:c", ns::C)
        .attr("xmlns:r", ns::R)
        .attr("r:id", rel_id)
        .end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Limits;
    use crate::xml::{Element, parse};

    fn series(name: &str, values: &[f64]) -> Series {
        Series {
            name: name.into(),
            values: values.iter().map(|v| Some(*v)).collect(),
            ..Series::default()
        }
    }

    fn cats(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("Q{i}")).collect()
    }

    fn parsed(chart: &Chart) -> Element {
        let (xml, _) = chart.to_parts("rId1").unwrap();
        parse(xml.as_bytes(), &Limits::default()).unwrap()
    }

    fn locals(el: &Element) -> Vec<&str> {
        el.elements().map(Element::local).collect()
    }

    #[test]
    fn a_bar_chart_refers_to_its_workbook() {
        let bar = PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap_width: 80,
        };
        let mut chart = Chart::new(
            bar,
            cats(3),
            vec![series("A & B", &[1.0, 2.5, 3.0]), series("C", &[4.0, 5.0])],
        );
        chart.title = Some("Sales".into());
        chart.legend = Some(Legend {
            position: "b",
            overlay: false,
        });
        let mut pkg = Package::new();
        let name = chart.add_to(&mut pkg, "/ppt").unwrap();
        assert_eq!(name, "/ppt/charts/chart1.xml");
        let book = pkg.target(&name, "rId1").unwrap();
        assert_eq!(book, "/ppt/embeddings/Microsoft_Excel_Sheet1.xlsx");

        let root = pkg.xml(&name, &Limits::default()).unwrap();
        let plot_area = root.path(ns::C, &["chart", "plotArea"]).unwrap();
        assert_eq!(
            locals(plot_area),
            ["layout", "barChart", "catAx", "valAx", "spPr"]
        );
        let bar = plot_area.child(ns::C, "barChart").unwrap();
        let ser: Vec<_> = bar.children_named(ns::C, "ser").collect();
        assert_eq!(ser.len(), 2);
        assert_eq!(
            locals(ser[0]),
            [
                "idx",
                "order",
                "tx",
                "spPr",
                "invertIfNegative",
                "cat",
                "val"
            ]
        );
        assert_eq!(
            ser[0].path(ns::C, &["tx", "strRef", "f"]).unwrap().text(),
            "Sheet1!$B$1"
        );
        assert_eq!(
            ser[1].path(ns::C, &["val", "numRef", "f"]).unwrap().text(),
            "Sheet1!$C$2:$C$4"
        );
        assert_eq!(
            ser[0].path(ns::C, &["cat", "strRef", "f"]).unwrap().text(),
            "Sheet1!$A$2:$A$4"
        );

        // The workbook holds what the caches say.
        let inner = Package::read(&pkg.get(&book).unwrap().data, &Limits::default()).unwrap();
        let sheet = inner
            .xml("/xl/worksheets/sheet1.xml", &Limits::default())
            .unwrap();
        let cells: Vec<_> = sheet
            .path(ns::S, &["sheetData"])
            .unwrap()
            .elements()
            .flat_map(|r| r.elements())
            .map(|c| format!("{}={}", c.attr("r").unwrap(), c.text()))
            .collect();
        assert_eq!(
            cells,
            [
                "B1=A & B", "C1=C", "A2=Q1", "B2=1", "C2=4", "A3=Q2", "B3=2.5", "C3=5", "A4=Q3",
                "B4=3"
            ]
        );
    }

    #[test]
    fn every_kind_writes_its_elements_in_schema_order() {
        let std = Grouping::Standard;
        let kinds = [
            (
                PlotKind::Line {
                    grouping: std,
                    smooth: true,
                    markers: true,
                },
                "lineChart",
                vec![
                    "idx",
                    "order",
                    "tx",
                    "spPr",
                    "marker",
                    "dLbls",
                    "trendline",
                    "cat",
                    "val",
                    "smooth",
                ],
            ),
            (
                PlotKind::Area {
                    grouping: Grouping::Stacked,
                },
                "areaChart",
                vec!["idx", "order", "tx", "spPr", "dLbls", "cat", "val"],
            ),
            (
                PlotKind::Pie,
                "pieChart",
                vec![
                    "idx", "order", "tx", "spPr", "dPt", "dPt", "dPt", "dLbls", "cat", "val",
                ],
            ),
            (
                PlotKind::Doughnut { hole: 60 },
                "doughnutChart",
                vec![
                    "idx", "order", "tx", "spPr", "dPt", "dPt", "dPt", "dLbls", "cat", "val",
                ],
            ),
            (
                PlotKind::Radar {
                    filled: false,
                    markers: true,
                },
                "radarChart",
                vec![
                    "idx", "order", "tx", "spPr", "marker", "dLbls", "cat", "val",
                ],
            ),
            (
                PlotKind::Scatter {
                    lines: false,
                    smooth: false,
                    markers: true,
                },
                "scatterChart",
                vec![
                    "idx",
                    "order",
                    "tx",
                    "spPr",
                    "marker",
                    "dLbls",
                    "trendline",
                    "xVal",
                    "yVal",
                    "smooth",
                ],
            ),
            (
                PlotKind::Bubble,
                "bubbleChart",
                vec![
                    "idx",
                    "order",
                    "tx",
                    "spPr",
                    "invertIfNegative",
                    "dLbls",
                    "trendline",
                    "xVal",
                    "yVal",
                    "bubbleSize",
                    "bubble3D",
                ],
            ),
        ];
        for (kind, tag, expected) in kinds {
            let mut s = series("S", &[1.0, 2.0, 3.0]);
            s.x_values = vec![Some(1.0), Some(2.0), Some(3.0)];
            s.sizes = vec![Some(1.0), Some(2.0), Some(3.0)];
            s.labels = Some(DataLabels {
                value: true,
                position: Some("outEnd"),
                ..DataLabels::default()
            });
            s.trendline = Some("linear");
            let chart = Chart::new(kind, cats(3), vec![s]);
            let root = parsed(&chart);
            let plot_area = root.path(ns::C, &["chart", "plotArea"]).unwrap();
            let group = plot_area
                .child(ns::C, tag)
                .unwrap_or_else(|| panic!("{tag}"));
            assert_eq!(
                locals(group.child(ns::C, "ser").unwrap()),
                expected,
                "{tag}"
            );
            let axes = plot_area
                .elements()
                .filter(|e| e.local().ends_with("Ax"))
                .count();
            assert_eq!(axes, if kind.is_round() { 0 } else { 2 }, "{tag}");
            // "outEnd" is only kept where the format allows it.
            let pos = group.path(ns::C, &["ser", "dLbls", "dLblPos"]).is_some();
            assert_eq!(pos, matches!(kind, PlotKind::Pie), "{tag}");
        }
    }

    #[test]
    fn a_combined_chart_has_a_secondary_axis() {
        let bar = PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Stacked,
            gap_width: 80,
        };
        let mut chart = Chart::new(bar, cats(2), vec![series("A", &[1.0, 2.0])]);
        chart.plots.push(Plot {
            kind: PlotKind::Line {
                grouping: Grouping::Standard,
                smooth: false,
                markers: false,
            },
            series: vec![series("B", &[0.1, 0.2])],
            secondary: true,
            labels: None,
        });
        let root = parsed(&chart);
        let plot_area = root.path(ns::C, &["chart", "plotArea"]).unwrap();
        assert_eq!(
            locals(plot_area),
            [
                "layout",
                "barChart",
                "lineChart",
                "catAx",
                "valAx",
                "catAx",
                "valAx",
                "spPr"
            ]
        );
        let line = plot_area.child(ns::C, "lineChart").unwrap();
        assert_eq!(
            line.path(ns::C, &["ser", "idx"]).unwrap().attr("val"),
            Some("1")
        );
        assert_eq!(
            line.path(ns::C, &["ser", "val", "numRef", "f"])
                .unwrap()
                .text(),
            "Sheet1!$C$2:$C$3"
        );
        let ids: Vec<_> = line
            .children_named(ns::C, "axId")
            .map(|e| e.attr("val").unwrap())
            .collect();
        assert_eq!(ids, ["333333333", "444444444"]);
    }

    #[test]
    fn the_axes_keep_their_sides_when_the_categories_are_reversed() {
        let bar = PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap_width: 80,
        };
        let mut chart = Chart::new(bar, cats(2), vec![series("A", &[1.0, 2.0])]);
        chart.plots.push(Plot {
            kind: PlotKind::Line {
                grouping: Grouping::PercentStacked,
                smooth: false,
                markers: false,
            },
            series: vec![series("B", &[0.1, 0.2])],
            secondary: true,
            labels: None,
        });
        let read = |chart: &Chart| -> Vec<[Option<String>; 3]> {
            let root = parsed(chart);
            root.path(ns::C, &["chart", "plotArea"])
                .unwrap()
                .children_named(ns::C, "valAx")
                .map(|a| {
                    let say = |n: &str, at: &str| {
                        let e = a.child(ns::C, n)?;
                        e.attr(at).map(str::to_owned)
                    };
                    [
                        say("crosses", "val"),
                        say("tickLblPos", "val"),
                        say("numFmt", "formatCode"),
                    ]
                })
                .collect()
        };
        let own = |a: &str, b: &str, c: Option<&str>| {
            [Some(a.to_owned()), Some(b.to_owned()), c.map(str::to_owned)]
        };
        assert_eq!(
            read(&chart),
            [
                own("autoZero", "low", None),
                own("max", "nextTo", Some("0%"))
            ]
        );
        chart.category_axis.reversed = true;
        assert_eq!(
            read(&chart),
            [
                own("max", "high", None),
                own("autoZero", "nextTo", Some("0%"))
            ]
        );
    }

    #[test]
    fn a_filled_radar_keeps_its_dashes() {
        let kind = PlotKind::Radar {
            filled: true,
            markers: false,
        };
        let mut s = series("A", &[1.0, 2.0, 3.0]);
        s.dash = Some("dash");
        let root = parsed(&Chart::new(kind, cats(3), vec![s]));
        let mut found = false;
        root.walk(&mut |e| found |= e.is(ns::A, "prstDash") && e.attr("val") == Some("dash"));
        assert!(found);
    }

    #[test]
    fn what_cannot_be_a_chart_is_refused() {
        let bar = PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap_width: 80,
        };
        assert!(Chart::new(bar, cats(1), vec![]).to_parts("rId1").is_err());
        let many = (0..=MAX_SERIES).map(|_| series("s", &[1.0])).collect();
        assert!(matches!(
            Chart::new(bar, cats(1), many).to_parts("rId1"),
            Err(Error::Limit { .. })
        ));
        let long = series("s", &vec![1.0; MAX_POINTS + 1]);
        assert!(matches!(
            Chart::new(bar, cats(1), vec![long]).to_parts("rId1"),
            Err(Error::Limit { .. })
        ));
        let mut mixed = Chart::new(PlotKind::Pie, cats(1), vec![series("s", &[1.0])]);
        mixed.plots.push(Plot {
            kind: bar,
            series: vec![series("t", &[1.0])],
            secondary: false,
            labels: None,
        });
        assert!(matches!(mixed.to_parts("rId1"), Err(Error::Invalid(_))));
    }

    #[test]
    fn values_that_are_not_numbers_become_gaps() {
        let bar = PlotKind::Bar {
            horizontal: true,
            grouping: Grouping::Standard,
            gap_width: 80,
        };
        let mut s = series("s", &[1.0, f64::NAN, f64::INFINITY]);
        s.values.push(None);
        let mut chart = Chart::new(bar, cats(4), vec![s]);
        chart.value_axis.min = Some(5.0);
        chart.value_axis.max = Some(1.0);
        let root = parsed(&chart);
        let cache = root
            .path(
                ns::C,
                &[
                    "chart", "plotArea", "barChart", "ser", "val", "numRef", "numCache",
                ],
            )
            .unwrap();
        assert_eq!(cache.children_named(ns::C, "pt").count(), 1);
        assert_eq!(
            cache.child(ns::C, "ptCount").unwrap().attr("val"),
            Some("4")
        );
        let scaling = root
            .path(ns::C, &["chart", "plotArea", "valAx", "scaling"])
            .unwrap();
        assert_eq!(locals(scaling), ["orientation"]);
    }
}
