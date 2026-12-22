//! New data for charts and tables that a file already holds. How they look
//! stays; what they show is exchanged.

use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::ns;
use kheru_ooxml::workbook::{self, Book, CellValue, SHEET_NAME, column_name, number};
use kheru_ooxml::xml::{Attr, Element, Node};

use crate::model::{ChartData, SeriesData};
use medu_template::format::Date;

/// What is wrong: where below the change, what, and what helps.
pub type Wrong = (String, String, Option<&'static str>);

fn wrong<T>(at: &str, message: impl Into<String>, hint: Option<&'static str>) -> Result<T, Wrong> {
    Err((at.to_owned(), message.into(), hint))
}

const WORKED_OUT: (&str, &str) = (
    "its bars are worked out from other numbers, as in a waterfall or a histogram; \
     such data cannot be changed here",
    "change the numbers in PowerPoint, or put a new chart in its place",
);

/// What is said of a histogram whose data is to be changed.
pub fn counted(data: &ChartData) -> Option<Wrong> {
    let at = match (&data.series, &data.categories) {
        (Some(_), _) => "/series",
        (None, Some(_)) => "/categories",
        (None, None) => return None,
    };
    Some((at.to_owned(), WORKED_OUT.0.to_owned(), Some(WORKED_OUT.1)))
}

/// Whether bars of the plot area stand on others that nobody sees.
fn is_propped(area: &Element) -> bool {
    area.children_named(ns::C, "barChart")
        .filter(|p| matches!(val(p, "grouping"), Some("stacked" | "percentStacked")))
        .flat_map(|p| p.children_named(ns::C, "ser"))
        .any(|s| c(s, "spPr").is_some_and(|p| p.child(ns::A, "noFill").is_some()))
}

/// Whether the chart is one that Kheru made: its bars are worked out by
/// formulas from numbers that are only in the workbook, as in a waterfall,
/// and its labels are read from there.
fn is_worked_out(area: &Element) -> bool {
    is_propped(area)
        && area
            .children_named(ns::C, "barChart")
            .filter_map(|p| c(p, "ser"))
            .any(|s| {
                let f = s.path(ns::C, &["tx", "strRef", "f"]).map(Element::text);
                let name = s.path(ns::C, &["tx", "strRef", "strCache", "pt", "v"]);
                name.is_some_and(|n| n.text() == "Base") && f.is_some_and(|f| !f.contains("$B$1"))
            })
}

/// Whether it can be seen in a chart that its numbers cannot be changed. A
/// histogram has to be looked up in its workbook besides, see
/// [`may_be_counted`].
pub fn is_fixed(root: &Element) -> bool {
    let Some(area) = root.path(ns::C, &["chart", "plotArea"]) else {
        return true;
    };
    let holds = |xy: bool| {
        area.elements()
            .any(|p| by_xy(p) == xy && c(p, "ser").is_some())
    };
    c(root, "pivotSource").is_some() || is_worked_out(area) || holds(true) == holds(false)
}

/// The name of a series, if the file says it.
fn name_of(ser: &Element) -> Option<String> {
    let name = points(c(ser, "tx"), 1).texts.into_iter().next().flatten();
    name.or_else(|| c(ser, "tx").and_then(|t| c(t, "v")).map(Element::text))
}

/// The place of a series in the order of the legend, as the file has it;
/// `at` is the one it has in the file.
fn order_of(ser: &Element, at: usize) -> usize {
    val(ser, "order").and_then(|v| v.parse().ok()).unwrap_or(at)
}

/// The names of the series in the order of the legend, which is the one a
/// change gives them in, and how many categories the first says it has.
pub fn legend(root: &Element) -> (Vec<String>, Option<u32>) {
    let area = root.path(ns::C, &["chart", "plotArea"]);
    let mut all: Vec<(usize, &Element)> = area
        .into_iter()
        .flat_map(Element::elements)
        .flat_map(|p| p.children_named(ns::C, "ser"))
        .enumerate()
        .map(|(at, s)| (order_of(s, at), s))
        .collect();
    all.sort_by_key(|(order, _)| *order);
    let mut categories = None;
    for cat in all.iter().filter_map(|(_, s)| c(s, "cat")).take(1) {
        cat.walk(&mut |e| {
            if e.is(ns::C, "ptCount") && categories.is_none() {
                categories = e.attr("val").and_then(|v| v.parse().ok());
            }
        });
    }
    let names = all.iter().map(|(_, s)| name_of(s).unwrap_or_default());
    (names.collect(), categories)
}

/// The first cell of the values of a chart whose columns may be counted in its
/// workbook, as those of a histogram: a single series that does not stand in
/// the second column.
pub fn may_be_counted(root: &Element) -> Option<String> {
    let mut found = Vec::new();
    root.walk(&mut |e| {
        if e.is(ns::C, "ser") && found.len() < 2 {
            let name = e.path(ns::C, &["tx", "strRef", "f"]).map(Element::text);
            let values = e.path(ns::C, &["val", "numRef", "f"]).map(Element::text);
            found.push((name, values));
        }
    });
    let [(Some(name), Some(values))] = &found[..] else {
        return None;
    };
    let cells = values.rsplit('!').next()?;
    let first = cells.split(':').next()?.replace('$', "");
    let sound = first.len() <= 12 && first.bytes().all(|b| b.is_ascii_alphanumeric());
    (name.ends_with("!$C$1") && sound && !first.is_empty()).then_some(first)
}

/// Whether a cell of a workbook counts values in ranges.
pub fn counts(book: &[u8], cell: &str, limits: &kheru_ooxml::Limits) -> bool {
    let Ok(book) = kheru_ooxml::opc::Package::read(book, limits) else {
        return false;
    };
    let name = format!("r=\"{cell}\"");
    let find = |data: &[u8], what: &[u8]| data.windows(what.len()).position(|w| w == what);
    book.parts()
        .filter(|(name, _)| name.contains("/worksheets/"))
        .any(|(_, p)| {
            let Some(at) = find(&p.data, name.as_bytes()) else {
                return false;
            };
            let rest = &p.data[at..];
            let rest = &rest[..find(rest, b"</c>").unwrap_or(rest.len())];
            find(rest, b"<f>COUNT").is_some()
        })
}

/// What a chart may hold.
pub struct Most {
    /// Values in all.
    pub points: usize,
    /// Series.
    pub series: usize,
    /// Characters of a name.
    pub label: usize,
}

/// What came of a chart.
pub struct Reworked {
    /// What its workbook has to hold; nothing, if the data stays.
    pub book: Option<Book>,
    /// Values it shows now.
    pub points: usize,
    /// What the author has to know, a sentence each.
    pub notes: Vec<String>,
}

/// The most bytes the names of categories take in all series together.
const MAX_NAMES: usize = 8_000_000;

/// The most points that get a colour of their own.
const MAX_COLOURED: usize = 200;

/// The categories of a chart.
enum Names {
    /// It has none.
    None,
    Texts(Vec<Option<String>>),
    /// Numbers or dates, with their format, and whether they are dates.
    Numbers(Vec<Option<f64>>, String, bool),
}

impl Names {
    fn len(&self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::Texts(t) => Some(t.len()),
            Self::Numbers(n, ..) => Some(n.len()),
        }
    }
}

/// One series with everything it shows.
#[derive(Default)]
struct Row {
    name: Option<String>,
    values: Vec<Option<f64>>,
    x: Vec<Option<f64>>,
    sizes: Vec<Option<f64>>,
    /// The formats of the numbers: values, x, sizes.
    formats: [String; 3],
    /// What the file names by a reference without saying what is there:
    /// values, x, sizes, the name.
    unknown: [bool; 4],
    /// Its place in the order of the legend, as the file has it.
    order: usize,
    /// Whether the chart it is in is one of stocks.
    stock: bool,
    /// How many points it had.
    had: usize,
}

fn c<'e>(e: &'e Element, name: &str) -> Option<&'e Element> {
    e.child(ns::C, name)
}

fn val<'e>(e: &'e Element, name: &str) -> Option<&'e str> {
    c(e, name)?.attr("val")
}

/// The points a chart remembers below an element.
#[derive(Default)]
struct Points {
    texts: Vec<Option<String>>,
    format: String,
    /// There is a reference, but not what was found there.
    unknown: bool,
    /// There are more than may be.
    more: bool,
}

fn points(el: Option<&Element>, most: usize) -> Points {
    let mut out: Vec<Option<String>> = Vec::new();
    let mut format = "General".to_owned();
    let (mut more, mut caches, mut refers) = (false, 0usize, false);
    let Some(el) = el else {
        return Points {
            format,
            ..Points::default()
        };
    };
    el.walk(&mut |e| {
        refers |= e.is(ns::C, "f");
        if !e.is(ns::C, "numCache")
            && !e.is(ns::C, "strCache")
            && !e.is(ns::C, "numLit")
            && !e.is(ns::C, "strLit")
        {
            return;
        }
        caches += 1;
        if let Some(f) = c(e, "formatCode") {
            format = f.text().chars().take(200).collect();
        }
        let count = val(e, "ptCount")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        more |= count > most;
        let count = count.min(most);
        if out.len() < count {
            out.resize(count, None);
        }
        for pt in e.children_named(ns::C, "pt") {
            let Some(i) = pt.attr("idx").and_then(|v| v.parse::<usize>().ok()) else {
                continue;
            };
            if i >= most {
                more = true;
                continue;
            }
            if out.len() <= i {
                out.resize(i + 1, None);
            }
            out[i] = c(pt, "v").map(Element::text);
        }
    });
    Points {
        texts: out,
        format,
        unknown: refers && caches == 0,
        more,
    }
}

fn numbers(texts: &[Option<String>]) -> Vec<Option<f64>> {
    texts
        .iter()
        .map(|t| {
            t.as_deref()?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        })
        .collect()
}

/// The day a spreadsheet counts for a date: days since the end of 1899.
fn serial(text: &str) -> Option<f64> {
    let date = Date::parse(text)?;
    let (y, m, d) = (
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
    );
    // Days of the Gregorian calendar, with years that begin in March.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 306 + 5) / 10 + d - 1;
    // The same count for 30 December 1899.
    let serial = days - 693_899;
    (serial > 60).then_some(serial as f64)
}

/// Whether a kind of chart places its points by x and y.
fn by_xy(plot: &Element) -> bool {
    matches!(plot.local(), "scatterChart" | "bubbleChart")
}

/// Builds the elements of a chart with the prefix the file uses.
struct Maker {
    prefix: String,
}

impl Maker {
    fn el(&self, local: &str) -> Element {
        Element::new(&format!("{}{local}", self.prefix), ns::C)
    }

    fn val(&self, local: &str, value: impl ToString) -> Element {
        let mut e = self.el(local);
        e.set_attr("val", value.to_string());
        e
    }

    fn text(&self, local: &str, text: &str) -> Element {
        let mut e = self.el(local);
        e.children.push(Node::Text(text.to_owned()));
        e
    }

    /// `tag` with a reference into the sheet and what it finds there.
    fn refer(
        &self,
        tag: &str,
        formula: &str,
        texts: Vec<Option<String>>,
        format: Option<&str>,
    ) -> Element {
        let kind = if format.is_some() { "num" } else { "str" };
        let mut cache = self.el(&format!("{kind}Cache"));
        if let Some(f) = format {
            cache
                .children
                .push(Node::Element(self.text("formatCode", f)));
        }
        cache
            .children
            .push(Node::Element(self.val("ptCount", texts.len())));
        for (i, t) in texts.iter().enumerate() {
            let Some(t) = t else { continue };
            let mut pt = self.el("pt");
            pt.set_attr("idx", i.to_string());
            pt.children.push(Node::Element(self.text("v", t)));
            cache.children.push(Node::Element(pt));
        }
        let mut source = self.el(&format!("{kind}Ref"));
        source.children.push(Node::Element(self.text("f", formula)));
        source.children.push(Node::Element(cache));
        let mut out = self.el(tag);
        out.children.push(Node::Element(source));
        out
    }
}

/// The cells of a column below its heading.
fn below(column: usize, count: usize) -> String {
    let name = column_name(column);
    format!("{SHEET_NAME}!${name}$2:${name}${}", count + 1)
}

fn shown(values: &[Option<f64>]) -> Vec<Option<String>> {
    values.iter().map(|v| v.map(number)).collect()
}

/// Puts an element where the old one stood, or before the first of those
/// that come after it.
fn put(ser: &mut Element, new: Element, later: &[&str]) {
    let local = new.local().to_owned();
    if let Some(old) = ser.child_mut(ns::C, &local) {
        *old = new;
        return;
    }
    let at = ser
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if later.contains(&e.local())))
        .unwrap_or(ser.children.len());
    ser.children.insert(at, Node::Element(new));
}

/// Whether something in an extension points into the old sheet.
fn points_into_sheet(e: &Element) -> bool {
    let mut found = false;
    e.walk(&mut |e| found |= matches!(e.local(), "f" | "sqref" | "datalabelsRange"));
    found
}

fn drop_stale(e: &mut Element) {
    e.children.retain(|n| match n {
        Node::Element(e) => !(e.local() == "extLst" && points_into_sheet(e)),
        Node::Text(_) => true,
    });
}

/// The colour a series is drawn in: that of its area, of its line or of
/// its points.
fn main_fill(ser: &Element) -> Option<Element> {
    let points = c(ser, "marker").and_then(|m| c(m, "spPr"));
    [c(ser, "spPr"), points]
        .into_iter()
        .flatten()
        .find_map(|props| {
            props
                .child(ns::A, "solidFill")
                .or_else(|| props.path(ns::A, &["ln", "solidFill"]))
        })
        .cloned()
}

fn recolour(e: &mut Element, old: &Element, new: &Element) {
    for child in e.elements_mut() {
        if child == old {
            *child = new.clone();
        } else {
            recolour(child, old, new);
        }
    }
}

/// Where every point has a colour of its own, as the slices of a pie, new
/// points get one too.
fn colour_points(ser: &mut Element, had: usize, n: usize) {
    let own: Vec<&Element> = ser.children_named(ns::C, "dPt").collect();
    let fills: Vec<Option<Element>> = own.iter().map(|p| main_fill(p)).collect();
    if had < 2 || n <= had || own.len() != had || fills[0] == fills[1] {
        return;
    }
    let (Some(like), Some(Some(old))) = (own.last(), fills.last()) else {
        return;
    };
    let mut new = Vec::new();
    for i in had..n.min(MAX_COLOURED) {
        let mut point = (*like).clone();
        point
            .children
            .retain(|n| !matches!(n, Node::Element(e) if e.local() == "extLst"));
        if let Some(e) = point.child_mut(ns::C, "idx") {
            e.set_attr("val", i.to_string());
        }
        recolour(&mut point, old, &accent(old, i));
        new.push(Node::Element(point));
    }
    let last = ser
        .children
        .iter()
        .rposition(|n| matches!(n, Node::Element(e) if e.is(ns::C, "dPt")));
    if let Some(at) = last {
        ser.children.splice(at + 1..at + 1, new);
    }
}

/// The fill `old` in the colour that comes at a place.
fn accent(old: &Element, place: usize) -> Element {
    let mut color = Element::new("a:schemeClr", ns::A);
    color.attrs.push(Attr {
        name: "xmlns:a".into(),
        ns: None,
        value: ns::A.into(),
    });
    color.set_attr("val", format!("accent{}", place % 6 + 1));
    let mut fill = old.clone();
    fill.children = vec![Node::Element(color)];
    fill
}

/// The smallest numbers that are not taken yet.
fn free(taken: &mut BTreeSet<usize>) -> usize {
    let n = (0..).find(|n| !taken.contains(n)).unwrap_or(0);
    taken.insert(n);
    n
}

/// Whether a label takes its text from cells of the old sheet.
fn from_cells(label: &Element) -> bool {
    let mut found = false;
    label.walk(&mut |e| {
        found |= e.local() == "dlblFieldTable"
            || e.local() == "fld"
                && e.attr("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("CELLRANGE") || t.starts_with('['));
    });
    found
}

/// A title that shows a cell becomes one with the same text of its own: the
/// cell is gone with the old workbook.
fn free_titles(e: &mut Element, prefix: &str) {
    for child in e.elements_mut() {
        free_titles(child, prefix);
    }
    if !e.is(ns::C, "title") {
        return;
    }
    let linked = c(e, "tx").filter(|t| c(t, "strRef").is_some());
    let Some(text) = linked.map(|t| points(Some(t), 1).texts.into_iter().flatten().next()) else {
        return;
    };
    // The look of a linked title stands beside it.
    let mut rich = c(e, "txPr").cloned().unwrap_or_else(|| {
        let mut made = Element::new("txPr", ns::C);
        for name in ["a:bodyPr", "a:p"] {
            let mut e = Element::new(name, ns::A);
            e.attrs.push(Attr {
                name: "xmlns:a".into(),
                ns: None,
                value: ns::A.into(),
            });
            made.children.push(Node::Element(e));
        }
        made
    });
    rich.name = format!("{prefix}rich");
    set_run(&mut rich, &text.unwrap_or_default());
    if let Some(tx) = e.child_mut(ns::C, "tx") {
        tx.children = vec![Node::Element(rich)];
    }
    e.children
        .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::C, "txPr")));
}

/// What the values of a chart reach over on an axis: from the lowest to the
/// highest, those that are stacked added up.
fn widen(range: &mut Option<(f64, f64)>, v: f64) {
    let (lo, hi) = range.unwrap_or((v, v));
    *range = Some((lo.min(v), hi.max(v)));
}

/// Ends of axes that were set at zero go where the new values cross it;
/// other ends that cut off values are told.
fn fit_axes(
    area: &mut Element,
    ranges: &BTreeMap<String, Option<(f64, f64)>>,
    notes: &mut Vec<String>,
) {
    for axis in area.elements_mut().filter(|e| e.is(ns::C, "valAx")) {
        let range = val(axis, "axId").and_then(|id| ranges.get(id)).copied();
        let Some((lo, hi)) = range.flatten() else {
            continue;
        };
        let Some(scaling) = axis.child_mut(ns::C, "scaling") else {
            continue;
        };
        let end = |name: &str| val(scaling, name).and_then(|v| v.parse::<f64>().ok());
        let (min, max) = (end("min"), end("max"));
        let gone = [
            ("min", min == Some(0.0) && lo < 0.0),
            ("max", max == Some(0.0) && hi > 0.0),
        ];
        for (name, _) in gone.iter().filter(|g| g.1) {
            scaling
                .children
                .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::C, name)));
        }
        if min.is_some_and(|m| m != 0.0 && lo < m) || max.is_some_and(|m| m != 0.0 && hi > m) {
            let show = |v: Option<f64>| v.map_or("…".to_owned(), number);
            notes.push(format!(
                "an axis of the chart is set from {} to {} and cuts off some of the new values",
                show(min),
                show(max)
            ));
        }
    }
}

/// A series that looks like another one, but in the next colour.
fn another(like: &Element, index: usize, place: usize) -> Element {
    let mut new = like.clone();
    new.children.retain(|n| match n {
        Node::Element(e) => !matches!(e.local(), "dPt" | "extLst" | "errBars" | "trendline"),
        Node::Text(_) => true,
    });
    // What single points are called belongs to their values.
    if let Some(labels) = new.child_mut(ns::C, "dLbls") {
        labels
            .children
            .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::C, "dLbl")));
    }
    if let Some(e) = new.child_mut(ns::C, "idx") {
        e.set_attr("val", index.to_string());
    }
    if let Some(old) = main_fill(like) {
        recolour(&mut new, &old, &accent(&old, place));
    }
    new
}

/// Takes the data of a chart apart, lays the new data over it and writes it
/// back, together with what its workbook has to hold.
pub fn chart(root: &mut Element, data: &ChartData, most: &Most) -> Result<Reworked, Wrong> {
    if !root.is(ns::C, "chartSpace") {
        return wrong("", "it is not a chart Kheru can read", None);
    }
    let make = Maker {
        prefix: root
            .name
            .rsplit_once(':')
            .map_or(String::new(), |(p, _)| format!("{p}:")),
    };
    if data.series.as_ref().is_some_and(Vec::is_empty) {
        return wrong(
            "/series",
            "the list is empty; a chart needs a series",
            Some("leave \"series\" out to keep the old ones, or remove the slide"),
        );
    }
    if data.categories.as_ref().is_some_and(Vec::is_empty) {
        return wrong("/categories", "a chart needs a category", None);
    }
    if data.series.is_none() && data.categories.is_none() {
        // The numbers stay, and so does the workbook.
        if let Some(title) = &data.title {
            set_title(root, title, &make.prefix)?;
        }
        return Ok(Reworked {
            book: None,
            points: 0,
            notes: Vec::new(),
        });
    }
    if c(root, "pivotSource").is_some() {
        return wrong(
            "",
            "the chart shows a pivot table, whose data cannot be changed",
            None,
        );
    }
    let given = data.series.as_deref().unwrap_or_default();
    let from_1904 =
        c(root, "date1904").is_some_and(|e| !matches!(e.attr("val"), Some("0" | "false")));
    let Some(area) = root.path(ns::C, &["chart", "plotArea"]) else {
        return wrong("", "the chart has no plot", None);
    };
    let dates = c(area, "dateAx").is_some();

    // What the file says, series by series.
    let mut rows: Vec<Row> = Vec::new();
    let mut names = Names::None;
    let mut stepped = false;
    let (mut xy, mut other, mut bubbles, mut pie) = (false, false, false, false);
    let mut used = BTreeSet::new();
    let mut notes: Vec<String> = Vec::new();
    let too_many = || {
        wrong(
            "",
            format!("the chart has more than {} values", most.points),
            None,
        )
    };
    let propped = is_propped(area);
    let worked_out = is_worked_out(area);
    let mut unnamed = false;
    let mut total = 0usize;
    for plot in area.elements().filter(|e| e.ns.as_ref() == ns::C) {
        for ser in plot.children_named(ns::C, "ser") {
            if rows.len() >= most.series {
                return wrong(
                    "",
                    format!("the chart has more than {} series", most.series),
                    None,
                );
            }
            if by_xy(plot) {
                xy = true;
                bubbles |= plot.local() == "bubbleChart";
            } else {
                other = true;
                pie |= matches!(plot.local(), "pieChart" | "pie3DChart" | "ofPieChart");
            }
            if let Some(i) = val(ser, "idx").and_then(|v| v.parse::<usize>().ok()) {
                used.insert(i);
            }
            let name = points(c(ser, "tx"), 1);
            let mut row = Row {
                name: name
                    .texts
                    .into_iter()
                    .next()
                    .flatten()
                    .or_else(|| c(ser, "tx").and_then(|t| c(t, "v")).map(Element::text)),
                order: order_of(ser, rows.len()),
                stock: plot.local() == "stockChart",
                ..Row::default()
            };
            let y = c(ser, "val").or_else(|| c(ser, "yVal"));
            if y.is_none() {
                return wrong("", "a series of the chart has no values", None);
            }
            let [y, x, size] =
                [y, c(ser, "xVal"), c(ser, "bubbleSize")].map(|e| points(e, most.points));
            if y.more || x.more || size.more {
                return too_many();
            }
            row.unknown = [y.unknown, x.unknown, size.unknown, name.unknown];
            row.values = numbers(&y.texts);
            row.had = y.texts.len();
            row.x = numbers(&x.texts);
            row.sizes = numbers(&size.texts);
            // Where x is a word, a program counts the points instead.
            if x.texts
                .iter()
                .zip(&row.x)
                .any(|(t, n)| t.is_some() && n.is_none())
            {
                row.x = (1..=row.x.len()).map(|i| Some(i as f64)).collect();
                if !given.get(rows.len()).is_some_and(|g| g.x.is_some()) {
                    notes.push(
                        "\"x\" was words in the file; the points are counted 1, 2, 3 now".into(),
                    );
                }
            }
            row.formats = [y.format, x.format, size.format];
            total += row.values.len() + row.x.len() + row.sizes.len();
            if total > most.points.saturating_mul(3) {
                return too_many();
            }
            if let Some(cat) = c(ser, "cat")
                && matches!(names, Names::None)
            {
                stepped = c(cat, "multiLvlStrRef").is_some();
                let found = points(Some(cat), most.points);
                if found.more {
                    return too_many();
                }
                unnamed = found.unknown;
                names = if c(cat, "numRef").is_some() || c(cat, "numLit").is_some() {
                    Names::Numbers(numbers(&found.texts), found.format, dates)
                } else {
                    Names::Texts(found.texts)
                };
            }
            rows.push(row);
        }
    }
    if rows.is_empty() {
        return wrong("", "the chart has no series", None);
    }
    if xy && other {
        return wrong(
            "",
            "the chart joins points by x and y with other kinds; its data cannot be changed yet",
            None,
        );
    }
    let before = rows.len();
    // Series are named in the order the legend shows, which need not be the
    // one they have in the file. `places[i]` is where the i-th of the file
    // stands.
    let mut sorted: Vec<usize> = (0..before).collect();
    sorted.sort_by_key(|i| rows[*i].order);
    let mut stands = vec![0usize; before];
    for (place, i) in sorted.iter().enumerate() {
        stands[*i] = place;
    }
    let mut by_file: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    let mut rows: Vec<Row> = sorted.iter().filter_map(|i| by_file[*i].take()).collect();
    let stocks = rows.iter().filter(|r| r.stock).count();

    // The new data over it.
    let props = |at: &str| wrong(at, WORKED_OUT.0, Some(WORKED_OUT.1));
    if worked_out {
        return props(if given.is_empty() {
            "/categories"
        } else {
            "/series"
        });
    }
    let long = |t: &str| t.chars().count() > most.label;
    if let Some(new) = &data.categories {
        if xy {
            return wrong(
                "/categories",
                "the chart places its points by \"x\"; it has no categories",
                None,
            );
        }
        if new.iter().any(|t| long(t)) {
            return wrong(
                "/categories",
                format!("a name has up to {} characters", most.label),
                None,
            );
        }
        names = match names {
            Names::Numbers(_, format, dates) if dates => {
                let shift = if from_1904 { 1462.0 } else { 0.0 };
                let days: Vec<Option<f64>> = new.iter().map(|t| Some(serial(t)? - shift)).collect();
                if let Some(i) = days.iter().position(Option::is_none) {
                    return wrong(
                        &format!("/categories/{i}"),
                        "the axis of this chart shows dates",
                        Some("write them as in \"2026-12-18\""),
                    );
                }
                Names::Numbers(days, format, true)
            }
            Names::Numbers(_, format, _)
                if new
                    .iter()
                    .all(|t| t.parse::<f64>().is_ok_and(f64::is_finite)) =>
            {
                Names::Numbers(new.iter().map(|t| t.parse().ok()).collect(), format, false)
            }
            _ => Names::Texts(new.iter().cloned().map(Some).collect()),
        };
    } else if stepped {
        return wrong(
            "",
            "the categories of the chart have several levels, which are not kept",
            Some("give \"categories\" with one name for each"),
        );
    }
    if !given.is_empty() {
        if given.len() != before && propped {
            return props("/series");
        }
        if stocks > 0 && given.len() != before {
            return wrong(
                "/series",
                format!("a chart of stocks keeps the number of its series: {before}"),
                None,
            );
        }
        if given.len() > most.series {
            return wrong(
                "/series",
                format!("a chart has up to {} series", most.series),
                None,
            );
        }
        if pie && before == 1 && given.len() > 1 {
            return wrong("/series", "a pie shows one series", None);
        }
        for (i, new) in given.iter().enumerate() {
            let at = format!("/series/{i}");
            if i >= rows.len() {
                let formats = rows.last().map(|r| r.formats.clone()).unwrap_or_default();
                if new.values.is_none() {
                    return wrong(
                        &at,
                        format!("the chart has {before} series; a new one needs \"values\""),
                        None,
                    );
                }
                rows.push(Row {
                    // Points that are placed by x share those of the first
                    // series if nothing else is said.
                    x: rows[0].x.clone(),
                    formats,
                    ..Row::default()
                });
            }
            let row = &mut rows[i];
            let SeriesData {
                name,
                values,
                x,
                sizes,
            } = new;
            if let Some(n) = name {
                if long(n) {
                    return wrong(
                        &format!("{at}/name"),
                        format!("a name has up to {} characters", most.label),
                        None,
                    );
                }
                row.name = Some(n.clone());
            }
            for (key, given, fits) in [("x", x, xy), ("sizes", sizes, bubbles)] {
                if given.is_some() && !fits {
                    return wrong(
                        &format!("{at}/{key}"),
                        format!("this kind of chart has no \"{key}\""),
                        None,
                    );
                }
            }
            if let Some(v) = values {
                row.values.clone_from(v);
            }
            if let Some(v) = x {
                row.x.clone_from(v);
            }
            if let Some(v) = sizes {
                row.sizes.clone_from(v);
            }
        }
        rows.truncate(given.len());
    }
    // What the file does not hold cannot be kept.
    for (i, row) in rows.iter().enumerate().take(before) {
        let new = given.get(i);
        for (k, key) in ["values", "x", "sizes", "name"].into_iter().enumerate() {
            let there = new.is_some_and(|n| match k {
                0 => n.values.is_some(),
                1 => n.x.is_some(),
                2 => n.sizes.is_some(),
                _ => n.name.is_some(),
            });
            if row.unknown[k] && !there {
                return wrong(
                    &format!("/series/{i}"),
                    format!("the file does not say what the \"{key}\" of the series are"),
                    Some("give them as well"),
                );
            }
        }
    }
    if unnamed && data.categories.is_none() {
        return wrong(
            "/categories",
            "the file does not say what the categories are",
            Some("give them as well"),
        );
    }
    // A series with fewer values than there are categories is written in the
    // file without those at the end; new data has to fit exactly.
    // Where the file names fewer categories than it has values, none of
    // the values goes.
    let longest = rows
        .iter()
        .enumerate()
        .filter(|(i, _)| names.len().is_none() || given.get(*i).is_none_or(|g| g.values.is_none()))
        .map(|(_, r)| r.values.len())
        .max()
        .unwrap_or(0);
    let count = match names.len() {
        Some(n) if data.categories.is_some() => n,
        Some(n) => n.max(longest),
        None => longest,
    };
    match &mut names {
        Names::None => {}
        Names::Texts(t) => t.resize(count, None),
        Names::Numbers(n, ..) => n.resize(count, None),
    }
    if count == 0 {
        return wrong("/series", "a chart needs a value", None);
    }
    // Every series repeats the names of the categories.
    let long = match &names {
        Names::Texts(t) => t.iter().flatten().map(String::len).sum::<usize>(),
        _ => 0,
    };
    if long.saturating_mul(rows.len()) > MAX_NAMES {
        return wrong("", "the names of the categories are too long", None);
    }
    for (i, row) in rows.iter_mut().enumerate() {
        let at = format!("/series/{i}");
        let new_one = given.get(i);
        let have = row.values.len();
        if xy {
            for (key, list) in [("x", &row.x), ("sizes", &row.sizes)] {
                let needed = key == "x" && (!list.is_empty() || new_one.is_some())
                    || key == "sizes" && bubbles;
                if needed && list.len() != have && new_one.is_some() {
                    return wrong(
                        &at,
                        format!("there are {have} \"values\" but {} \"{key}\"", list.len()),
                        None,
                    );
                }
            }
            row.x.resize(have, None);
            if bubbles {
                row.sizes.resize(have, None);
            }
        } else if have != count {
            let new = new_one.is_some_and(|g| g.values.is_some());
            if new || data.categories.is_some() {
                return wrong(
                    &at,
                    format!("the series has {have} values, but there are {count} categories"),
                    Some("give one value for each category, null for a gap"),
                );
            }
            row.values.resize(count, None);
        }
    }
    let shown_points = rows.iter().map(|r| r.values.len().max(1)).sum::<usize>();
    if shown_points > most.points {
        return wrong(
            "",
            format!("a chart has up to {} values", most.points),
            None,
        );
    }

    // The sheet, and where each series stands in it.
    let number_cell = |v: &Option<f64>| v.map_or(CellValue::Empty, CellValue::Number);
    let mut columns: Vec<Vec<CellValue>> = Vec::new();
    let mut formats: Vec<String> = Vec::new();
    let mut places: Vec<(usize, usize, usize)> = Vec::new();
    if !xy {
        let mut first = vec![CellValue::Empty];
        match &names {
            Names::None => {}
            Names::Texts(t) => first.extend(
                t.iter()
                    .map(|t| t.clone().map_or(CellValue::Empty, CellValue::Text)),
            ),
            Names::Numbers(n, _, true) => first.extend(
                n.iter()
                    .map(|v| v.map_or(CellValue::Empty, CellValue::Date)),
            ),
            Names::Numbers(n, ..) => first.extend(n.iter().map(number_cell)),
        }
        columns.push(first);
        formats.push(match &names {
            Names::Numbers(_, f, false) => f.clone(),
            _ => String::new(),
        });
    }
    for row in &rows {
        let head = row.name.clone().map_or(CellValue::Empty, CellValue::Text);
        let mut add = |head: CellValue, values: &[Option<f64>], format: &str| {
            formats.push(format.to_owned());
            let mut column = vec![head];
            column.extend(values.iter().map(number_cell));
            columns.push(column);
            columns.len() - 1
        };
        let x = if xy {
            add(CellValue::Text("X".into()), &row.x, &row.formats[1])
        } else {
            0
        };
        let y = add(head, &row.values, &row.formats[0]);
        let size = if bubbles {
            add(CellValue::Text("Size".into()), &row.sizes, &row.formats[2])
        } else {
            0
        };
        places.push((x, y, size));
    }
    let tall = columns.iter().map(Vec::len).max().unwrap_or(0);
    let sheet: Vec<Vec<CellValue>> = (0..tall)
        .map(|r| {
            columns
                .iter()
                .map(|c| c.get(r).cloned().unwrap_or(CellValue::Empty))
                .collect()
        })
        .collect();

    // Back into the chart.
    // The row of each series, in the order of the file.
    let mut which: Vec<usize> = Vec::new();
    drop_stale(root);
    free_titles(root, &make.prefix);
    let Some(area) = root
        .child_mut(ns::C, "chart")
        .and_then(|e| e.child_mut(ns::C, "plotArea"))
    else {
        return wrong("", "the chart has no plot", None);
    };
    let mut index = 0;
    for plot in area.elements_mut().filter(|e| e.ns.as_ref() == ns::C) {
        drop_stale(plot);
        let mut kept = Vec::with_capacity(plot.children.len());
        for node in std::mem::take(&mut plot.children) {
            match node {
                Node::Element(e) if e.is(ns::C, "ser") => {
                    let place = stands[index];
                    index += 1;
                    if place >= rows.len() {
                        continue;
                    }
                    // New series follow the last one and look like it.
                    let more: Vec<Element> = if place + 1 == before {
                        (before..rows.len())
                            .map(|i| another(&e, free(&mut used), i))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    which.push(place);
                    which.extend(before..before + more.len());
                    kept.push(Node::Element(e));
                    kept.extend(more.into_iter().map(Node::Element));
                }
                other => kept.push(other),
            }
        }
        plot.children = kept;
    }
    // A plot without series is nothing a program expects.
    area.children.retain(|n| match n {
        Node::Element(e) => {
            !(e.ns.as_ref() == ns::C && e.local().ends_with("Chart") && c(e, "ser").is_none())
        }
        Node::Text(_) => true,
    });
    // Nor are axes nothing is drawn on.
    let on: BTreeSet<String> = area
        .elements()
        .filter(|e| e.local().ends_with("Chart"))
        .flat_map(|p| p.children_named(ns::C, "axId"))
        .filter_map(|a| a.attr("val").map(str::to_owned))
        .collect();
    area.children.retain(|n| match n {
        Node::Element(e) => {
            !(e.ns.as_ref() == ns::C && e.local().ends_with("Ax"))
                || val(e, "axId").is_none_or(|id| on.contains(id))
        }
        Node::Text(_) => true,
    });
    // How far the values reach on each axis.
    let mut ranges: BTreeMap<String, Option<(f64, f64)>> = BTreeMap::new();
    let mut next = 0;
    for plot in area.elements().filter(|e| e.local().ends_with("Chart")) {
        let mine = plot.children_named(ns::C, "ser").count();
        let shown = &which[next.min(which.len())..(next + mine).min(which.len())];
        next += mine;
        let ids: Vec<&str> = plot
            .children_named(ns::C, "axId")
            .filter_map(|a| a.attr("val"))
            .collect();
        let stacked = matches!(val(plot, "grouping"), Some("stacked"));
        let shares = matches!(val(plot, "grouping"), Some("percentStacked"));
        for (k, id) in ids.iter().enumerate() {
            let range = ranges.entry((*id).to_owned()).or_default();
            if stacked || shares {
                for i in 0..count {
                    let (mut down, mut up) = (0.0, 0.0);
                    for v in shown.iter().filter_map(|r| *rows[*r].values.get(i)?) {
                        if v < 0.0 { down += v } else { up += v }
                    }
                    let all = (up - down).max(f64::MIN_POSITIVE);
                    let by = if shares { all } else { 1.0 };
                    widen(range, down / by);
                    widen(range, up / by);
                }
                continue;
            }
            for r in shown {
                let list = if xy && k == 0 {
                    &rows[*r].x
                } else {
                    &rows[*r].values
                };
                list.iter().flatten().for_each(|v| widen(range, *v));
            }
        }
    }
    fit_axes(area, &ranges, &mut notes);

    let all = area
        .elements_mut()
        .filter(|e| e.ns.as_ref() == ns::C)
        .flat_map(|p| p.elements_mut().filter(|e| e.is(ns::C, "ser")));
    let (mut errors, mut told, mut own_text) = (false, false, false);
    for (ser, place) in all.zip(&which) {
        let (row, (x, y, size)) = (&rows[*place], &places[*place]);
        let n = row.values.len();
        // New series and old ones are counted through as the legend has them.
        if rows.len() > before
            && let Some(e) = ser.child_mut(ns::C, "order")
        {
            e.set_attr("val", place.to_string());
        }
        let beyond = |e: &Element| {
            val(e, "idx")
                .and_then(|v| v.parse::<usize>().ok())
                .is_some_and(|i| i >= n)
        };
        ser.children.retain(|node| match node {
            Node::Element(e) if e.is(ns::C, "dPt") => !beyond(e),
            Node::Element(e) if e.is(ns::C, "errBars") => {
                let own = val(e, "errValType") == Some("cust");
                errors |= own;
                !own
            }
            _ => true,
        });
        colour_points(ser, row.had, n);
        if let Some(labels) = ser.child_mut(ns::C, "dLbls") {
            labels.children.retain(|node| match node {
                Node::Element(e) if e.is(ns::C, "dLbl") => {
                    let cells = from_cells(e);
                    told |= cells;
                    !cells && !beyond(e)
                }
                _ => true,
            });
            for label in labels.elements_mut().filter(|e| e.is(ns::C, "dLbl")) {
                drop_stale(label);
                own_text |= c(label, "tx").is_some()
                    && given.get(*place).is_some_and(|g| g.values.is_some());
            }
            drop_stale(labels);
        }
        drop_stale(ser);
        let head = |column: usize| format!("{SHEET_NAME}!${}$1", column_name(column));
        match &row.name {
            Some(name) => put(
                ser,
                make.refer("tx", &head(*y), vec![Some(name.clone())], None),
                &[
                    "spPr",
                    "invertIfNegative",
                    "pictureOptions",
                    "marker",
                    "explosion",
                    "dPt",
                    "dLbls",
                    "trendline",
                    "errBars",
                    "cat",
                    "xVal",
                    "val",
                    "yVal",
                    "shape",
                    "smooth",
                    "bubbleSize",
                    "bubble3D",
                    "extLst",
                ],
            ),
            None => ser
                .children
                .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::C, "tx"))),
        }
        if xy {
            put(
                ser,
                make.refer("xVal", &below(*x, n), shown(&row.x), Some(&row.formats[1])),
                &["yVal", "bubbleSize", "bubble3D", "smooth", "extLst"],
            );
            put(
                ser,
                make.refer(
                    "yVal",
                    &below(*y, n),
                    shown(&row.values),
                    Some(&row.formats[0]),
                ),
                &["bubbleSize", "bubble3D", "smooth", "extLst"],
            );
            if bubbles {
                put(
                    ser,
                    make.refer(
                        "bubbleSize",
                        &below(*size, n),
                        shown(&row.sizes),
                        Some(&row.formats[2]),
                    ),
                    &["bubble3D", "extLst"],
                );
            }
            continue;
        }
        let cat = match &names {
            Names::None => None,
            Names::Texts(t) => Some(make.refer("cat", &below(0, n), t.clone(), None)),
            Names::Numbers(v, f, _) => Some(make.refer("cat", &below(0, n), shown(v), Some(f))),
        };
        if let Some(cat) = cat {
            put(ser, cat, &["val", "shape", "smooth", "extLst"]);
        }
        put(
            ser,
            make.refer(
                "val",
                &below(*y, n),
                shown(&row.values),
                Some(&row.formats[0]),
            ),
            &["shape", "smooth", "extLst"],
        );
    }
    for (on, note) in [
        (errors, "error bars with values of their own do not stay"),
        (told, "labels that took their text from cells do not stay"),
        (
            own_text,
            "some labels have a text of their own, which stays; it may not fit the new values",
        ),
    ] {
        if on {
            notes.push(note.into());
        }
    }
    if let Some(title) = &data.title {
        set_title(root, title, &make.prefix)?;
    }
    notes.dedup();
    Ok(Reworked {
        book: Some(Book {
            rows: sheet,
            formats,
            from_1904,
        }),
        points: shown_points,
        notes,
    })
}

/// Another title for a chart that has one, in the format of the old one.
fn set_title(root: &mut Element, text: &str, prefix: &str) -> Result<(), Wrong> {
    if let Some(title) = root
        .child_mut(ns::C, "chart")
        .and_then(|e| e.child_mut(ns::C, "title"))
    {
        free_titles(title, prefix);
    }
    let para = root
        .child_mut(ns::C, "chart")
        .and_then(|e| e.child_mut(ns::C, "title"))
        .and_then(|e| e.child_mut(ns::C, "tx"))
        .and_then(|e| e.child_mut(ns::C, "rich"));
    let Some(rich) = para else {
        return wrong(
            "/title",
            "the chart has no title of its own that could be changed",
            None,
        );
    };
    if set_run(rich, text) {
        Ok(())
    } else {
        wrong("/title", "the title of the chart cannot be read", None)
    }
}

/// Leaves one paragraph with one run, which says the text in the format of
/// what was there.
pub fn set_run(rich: &mut Element, text: &str) -> bool {
    let mut first = true;
    rich.children.retain(|n| match n {
        Node::Element(e) if e.is(ns::A, "p") => std::mem::take(&mut first),
        _ => true,
    });
    let Some(para) = rich.child_mut(ns::A, "p") else {
        return false;
    };
    let prefix = para
        .name
        .rsplit_once(':')
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let props = para
        .elements()
        .find(|e| e.is(ns::A, "r"))
        .and_then(|r| r.child(ns::A, "rPr"))
        .cloned();
    para.children.retain(|n| match n {
        Node::Element(e) => !matches!(e.local(), "r" | "br" | "fld" | "m"),
        Node::Text(_) => true,
    });
    let mut t = Element::new(&format!("{prefix}t"), ns::A);
    t.children.push(Node::Text(text.replace(['\n', '\r'], " ")));
    let mut run = Element::new(&format!("{prefix}r"), ns::A);
    run.children.extend(props.map(Node::Element));
    run.children.push(Node::Element(t));
    let at = para
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.is(ns::A, "endParaRPr")))
        .unwrap_or(para.children.len());
    para.children.insert(at, Node::Element(run));
    true
}

/// Makes the chart name its workbook by this relationship.
pub fn name_workbook(root: &mut Element, rel: &str) -> Option<String> {
    let old = c(root, "externalData").and_then(|e| e.attr_ns(ns::R, "id").map(str::to_owned));
    let prefix = root
        .name
        .rsplit_once(':')
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let mut data = Element::new(&format!("{prefix}externalData"), ns::C);
    data.attrs.push(Attr {
        name: "xmlns:r".into(),
        ns: None,
        value: ns::R.into(),
    });
    data.attrs.push(Attr {
        name: "r:id".into(),
        ns: Some(std::sync::Arc::from(ns::R)),
        value: rel.to_owned(),
    });
    let mut update = Element::new(&format!("{prefix}autoUpdate"), ns::C);
    update.set_attr("val", "0");
    data.children.push(Node::Element(update));
    put(root, data, &["printSettings", "userShapes", "extLst"]);
    old
}

/// The workbook with the data of a chart.
pub fn book(book: &Book) -> Result<Vec<u8>, String> {
    workbook::write_book(book).map_err(|e| e.to_string())
}

/// Where the rows of a table lie: how many at the top name the columns and
/// how many at the bottom hold totals.
pub struct Zones {
    /// Rows at the top.
    pub head: usize,
    /// Rows at the bottom.
    pub foot: usize,
    /// Columns the table had before.
    pub columns: usize,
}

/// The value of a switch of a table.
fn is_on(table: &Element, name: &str) -> bool {
    table
        .child(ns::A, "tblPr")
        .and_then(|p| p.attr(name))
        .is_some_and(|v| v == "1" || v == "true")
}

fn is_merged(cell: &Element) -> bool {
    ["gridSpan", "rowSpan"]
        .iter()
        .any(|n| cell.attr(n).is_some_and(|v| v != "1"))
        || is_covered(cell)
}

/// The lines below the cells of a row.
fn lines_below(row: &Element) -> Vec<Option<Element>> {
    row.children_named(ns::A, "tc")
        .map(|c| c.path(ns::A, &["tcPr", "lnB"]).cloned())
        .collect()
}

/// The lines above the cells of a row, as they would stand below some.
fn line_above(row: &Element) -> Vec<Option<Element>> {
    row.children_named(ns::A, "tc")
        .map(|c| {
            let mut line = c.path(ns::A, &["tcPr", "lnT"])?.clone();
            line.name = line.name.replace("lnT", "lnB");
            Some(line)
        })
        .collect()
}

/// Gives the cells of a row other lines below them.
fn set_lines_below(row: &mut Element, lines: &[Option<Element>]) {
    let cells = row.elements_mut().filter(|e| e.is(ns::A, "tc"));
    for (cell, line) in cells.zip(lines) {
        let Some(props) = cell.child_mut(ns::A, "tcPr") else {
            continue;
        };
        props
            .children
            .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::A, "lnB")));
        if let Some(line) = line {
            let at = props
                .children
                .iter()
                .position(
                    |n| matches!(n, Node::Element(e) if !matches!(e.local(), "lnL" | "lnR" | "lnT")),
                )
                .unwrap_or(props.children.len());
            props.children.insert(at, Node::Element(line.clone()));
        }
    }
}

/// Whether a cell lies below one that was merged.
pub fn is_covered(cell: &Element) -> bool {
    ["hMerge", "vMerge"]
        .iter()
        .any(|n| cell.attr(n).is_some_and(|v| v == "1" || v == "true"))
}

/// The shape a table is to get.
pub struct Wanted {
    /// Rows given for the top, the body and the bottom.
    pub header: usize,
    /// None if the body stays.
    pub rows: Option<usize>,
    /// Rows at the bottom.
    pub footer: usize,
    /// Cells in every row that is given.
    pub columns: Option<usize>,
    /// The most rows a table may have.
    pub most_rows: usize,
}

/// Gives a table the rows and columns that are wanted; new ones look like
/// those that are there. `spend` pays for what is copied. Says which rows
/// the given ones are, and which rows of the body are new.
pub fn table(
    table: &mut Element,
    wanted: &Wanted,
    spend: &mut dyn FnMut(usize) -> bool,
) -> Result<(Zones, Vec<bool>), Wrong> {
    const SPENT: &str = "the changes add more text than a file can hold";
    let grid = table
        .child(ns::A, "tblGrid")
        .map_or(0, |g| g.children_named(ns::A, "gridCol").count());
    let count = table.children_named(ns::A, "tr").count();
    if grid == 0 || count == 0 {
        return wrong("", "the table has no rows or columns", None);
    }
    // A single row may be said to be the first and the last one.
    let head = if wanted.header > 0 {
        wanted.header
    } else {
        usize::from(is_on(table, "firstRow") && !(count == 1 && wanted.footer == 1))
    };
    let zones = Zones {
        head,
        foot: if wanted.footer > 0 {
            wanted.footer
        } else {
            usize::from(is_on(table, "lastRow") && !(count == 1 && head == 1))
        },
        columns: grid,
    };
    if zones.head + zones.foot > count {
        return wrong(
            "",
            format!("the table has {count} rows, fewer than the header and footer given"),
            None,
        );
    }
    let body = count - zones.head - zones.foot;
    let merged = |rows: std::ops::Range<usize>, table: &Element| {
        table
            .children_named(ns::A, "tr")
            .enumerate()
            .filter(|(i, _)| rows.contains(i))
            .any(|(_, r)| r.children_named(ns::A, "tc").any(is_merged))
    };
    let columns = wanted.columns.unwrap_or(grid);
    if columns != grid {
        if zones.head > 0 && wanted.header == 0 {
            return wrong(
                "",
                format!("the table has {grid} columns and gets {columns}: say what the header is"),
                Some("give \"header\" as well, with a text for each column"),
            );
        }
        if body > 0 && wanted.rows.is_none() || zones.foot > 0 && wanted.footer == 0 {
            return wrong(
                "",
                format!("the table has {grid} columns and gets {columns}: give all its rows"),
                None,
            );
        }
        if merged(0..count, table) {
            return wrong(
                "",
                "columns of a table with merged cells cannot be added or taken away",
                None,
            );
        }
    }
    let rows = wanted.rows.unwrap_or(body);
    if rows != body && merged(zones.head..zones.head + body, table) {
        return wrong(
            "/rows",
            format!("the rows of the table hold merged cells, so their number has to stay: {body}"),
            None,
        );
    }
    let after = zones.head + rows + zones.foot;
    if after > wanted.most_rows && after > count {
        return wrong(
            "/rows",
            format!(
                "the table gets {after} rows with those that stay; {} is the most",
                wanted.most_rows
            ),
            None,
        );
    }
    if zones.head + rows + zones.foot == 0 {
        return wrong("/rows", "a table needs a row", None);
    }
    if rows > 0 && body == 0 {
        return wrong(
            "/rows",
            "the table has no row between header and footer whose look new rows could take",
            None,
        );
    }

    // Columns first, then rows.
    let width = |e: &Element| {
        e.attr("w")
            .and_then(|w| w.parse::<f64>().ok())
            .filter(|w| w.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0e9)
    };
    let total: f64 = table
        .child(ns::A, "tblGrid")
        .map_or(0.0, |g| g.children_named(ns::A, "gridCol").map(width).sum());
    if columns != grid {
        for part in table.elements_mut() {
            let name = match part.local() {
                "tblGrid" => "gridCol",
                "tr" => "tc",
                _ => continue,
            };
            let extra = columns.saturating_sub(grid);
            let last = part.children_named(ns::A, name).last().cloned();
            if let Some(mut new) = last.filter(|_| extra > 0) {
                // What tells columns apart may stand only once.
                new.children.retain(
                    |n| !matches!(n, Node::Element(e) if e.local() == "extLst" && name == "gridCol"),
                );
                empty(&mut new);
                if !spend(crate::edit::size(&new).saturating_mul(extra)) {
                    return wrong("", SPENT, None);
                }
                let at = part
                    .children
                    .iter()
                    .rposition(|n| matches!(n, Node::Element(e) if e.is(ns::A, name)))
                    .map_or(0, |i| i + 1);
                part.children
                    .splice(at..at, (0..extra).map(|_| Node::Element(new.clone())));
            }
            let mut seen = 0;
            part.children.retain(|n| match n {
                Node::Element(e) if e.is(ns::A, name) => {
                    seen += 1;
                    seen <= columns
                }
                _ => true,
            });
            if name == "gridCol" {
                // The table stays as wide as it was.
                let new: f64 = part.children_named(ns::A, name).map(width).sum();
                let goal = if new > 0.0 { total / new } else { 1.0 };
                for e in part.elements_mut().filter(|e| e.is(ns::A, name)) {
                    let w = width(e) * goal;
                    e.set_attr("w", (w.round() as i64).to_string());
                }
            }
        }
    }
    let mut fresh = vec![false; rows];
    if rows != body {
        let at: Vec<usize> = table
            .children
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::Element(e) if e.is(ns::A, "tr")))
            .map(|(i, _)| i)
            .skip(zones.head)
            .take(body)
            .collect();
        let end = at.last().map_or(0, |i| i + 1);
        // The line below the last row belongs to the end of the body, such
        // as one above a total: it moves to the row that is last now.
        let lines = |table: &Element, i: Option<&usize>| match i.map(|i| &table.children[*i]) {
            Some(Node::Element(e)) => lines_below(e),
            _ => Vec::new(),
        };
        let closing = lines(table, at.last());
        let between = match at.len().checked_sub(2) {
            Some(i) => lines(table, at.get(i)),
            // A single row does not tell whether its line is one between rows
            // or the last one. It is the former if the header has the same.
            None => {
                let mut trs = table.children_named(ns::A, "tr");
                let head = zones.head.checked_sub(1).and_then(|i| trs.nth(i));
                let same = head.is_some_and(|h| lines_below(h) == closing);
                // Otherwise the line above it is the one between rows.
                let above = match at.last().map(|i| &table.children[*i]) {
                    Some(Node::Element(e)) => line_above(e),
                    _ => Vec::new(),
                };
                if zones.foot == 0 && same {
                    closing.clone()
                } else {
                    above
                }
            }
        };
        if let Some(Node::Element(e)) = at.last().map(|i| &mut table.children[*i]) {
            set_lines_below(e, &between);
        }
        if rows > body {
            // Rows may be striped by hand, so new ones repeat the last two.
            let like: Vec<Element> = at[body.saturating_sub(2)..]
                .iter()
                .filter_map(|i| match &table.children[*i] {
                    Node::Element(e) => {
                        let mut e = e.clone();
                        e.children
                            .retain(|n| !matches!(n, Node::Element(e) if e.local() == "extLst"));
                        empty(&mut e);
                        Some(e)
                    }
                    Node::Text(_) => None,
                })
                .collect();
            let weight: usize = like.iter().map(crate::edit::size).max().unwrap_or(0);
            if like.is_empty() || !spend(weight.saturating_mul(rows - body)) {
                return wrong("/rows", SPENT, None);
            }
            let new: Vec<Node> = (0..rows - body)
                .map(|i| Node::Element(like[i % like.len()].clone()))
                .collect();
            table.children.splice(end..end, new);
            fresh[body..].fill(true);
        } else {
            let gone: BTreeSet<usize> = at[rows..].iter().copied().collect();
            let mut i = 0;
            table.children.retain(|_| {
                i += 1;
                !gone.contains(&(i - 1))
            });
        }
        let last = table
            .elements_mut()
            .filter(|e| e.is(ns::A, "tr"))
            .nth((zones.head + rows).saturating_sub(1));
        if let Some(row) = last.filter(|_| rows > 0) {
            set_lines_below(row, &closing);
        }
    }
    // A cell reaches no further down than the table.
    let trs = table.elements_mut().filter(|e| e.is(ns::A, "tr"));
    for (i, row) in trs.enumerate() {
        let room = after.saturating_sub(i).max(1);
        for cell in row.elements_mut().filter(|e| e.is(ns::A, "tc")) {
            let span = cell.attr("rowSpan").and_then(|v| v.parse::<usize>().ok());
            if span.is_some_and(|s| s > room) {
                cell.set_attr("rowSpan", room.to_string());
            }
        }
    }
    Ok((zones, fresh))
}

/// Takes the text out of what is copied for its look.
fn empty(e: &mut Element) {
    if e.is(ns::A, "t") {
        e.children.clear();
    }
    for child in e.elements_mut() {
        empty(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_like_a_spreadsheet() {
        assert_eq!(serial("1970-01-01"), Some(25_569.0));
        assert_eq!(serial("2026-12-18"), Some(46_374.0));
        assert_eq!(serial("2024-02-29"), Some(45_351.0));
        assert_eq!(serial("2000-03-01"), Some(36_586.0));
        assert_eq!(serial("December"), None);
        assert_eq!(serial("1850-01-01"), None);
    }
}
