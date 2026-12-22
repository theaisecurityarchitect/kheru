//! New data for charts of the kinds PowerPoint has since 2016 that a file
//! already holds. How they look stays: in a sunburst and a treemap the
//! colours of the parts that stay, and in all the labels and the title.

use std::collections::{BTreeMap, HashMap, HashSet};

use kheru_ooxml::chartex::{NS_CX, TreeChart, TreeKind};
use kheru_ooxml::color::{Color, ColorBase};
use kheru_ooxml::ns;
use kheru_ooxml::xml::{Element, Node};

use crate::model::{ChartData, ChartEl, ChartKind, LabelSpec, Labels, SeriesSpec, TreeNode};
use crate::rework::Wrong;

/// What is known of the chart as the file has it.
pub struct Old {
    /// How the parts are drawn.
    pub kind: TreeKind,
    /// The title it shows.
    pub title: Option<String>,
    /// Whether labels hold the names, and whether they hold the values.
    shown: (bool, bool),
    /// The colour of the parts, by the names that lead to them.
    pub colors: HashMap<Vec<String>, Color>,
    /// The colour of the line between the parts.
    pub separator: Option<Color>,
    /// The colour of the title.
    pub ink: Option<Color>,
    /// Whether each part has a colour of its own.
    each: bool,
    /// The format of the numbers in the data, and that of the labels.
    format: Option<String>,
    labels: Option<String>,
}

/// A format of numbers that says something.
fn usable(format: Option<&str>) -> Option<String> {
    let f = format.filter(|f| !f.is_empty() && *f != "General" && f.len() <= 200)?;
    (!f.contains(char::is_control)).then(|| f.to_owned())
}

/// The format of the numbers of a set of data.
fn format_of(data: &Element) -> Option<String> {
    usable(
        data.path(NS_CX, &["numDim", "lvl"])
            .and_then(|l| l.attr("formatCode")),
    )
}

fn cx<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.child(NS_CX, name)
}

fn series(root: &Element) -> Option<&Element> {
    let region = root.path(NS_CX, &["chart", "plotArea", "plotAreaRegion"])?;
    let mut all = region.children_named(NS_CX, "series");
    let one = all.next()?;
    all.next().is_none().then_some(one)
}

fn series_mut(root: &mut Element) -> Option<&mut Element> {
    root.child_mut(NS_CX, "chart")?
        .child_mut(NS_CX, "plotArea")?
        .child_mut(NS_CX, "plotAreaRegion")?
        .child_mut(NS_CX, "series")
}

/// The names that lead to each part, in the order PowerPoint counts them.
fn parts(root: &Element, most: usize) -> Vec<Vec<String>> {
    let Some(names) = root.path(NS_CX, &["chartData", "data"]).and_then(|d| {
        d.children_named(NS_CX, "strDim")
            .find(|s| s.attr("type") == Some("cat"))
    }) else {
        return Vec::new();
    };
    // Row by row, the first level first.
    let mut rows: BTreeMap<usize, Vec<Option<String>>> = BTreeMap::new();
    let levels: Vec<&Element> = names.children_named(NS_CX, "lvl").collect();
    let levels = &levels[..levels.len().min(kheru_ooxml::chartex::MAX_LEVELS)];
    for (depth, level) in levels.iter().rev().enumerate() {
        for point in level.children_named(NS_CX, "pt").take(most) {
            let Some(row) = point.attr("idx").and_then(|i| i.parse::<usize>().ok()) else {
                continue;
            };
            if row >= most {
                continue;
            }
            let cells = rows.entry(row).or_insert_with(|| vec![None; levels.len()]);
            cells[depth] = Some(point.text()).filter(|t| !t.is_empty());
        }
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut last: Vec<String> = Vec::new();
    for cells in rows.into_values() {
        let Some(deepest) = cells.iter().rposition(Option::is_some) else {
            continue;
        };
        // A name that is left out is that of the row above.
        let way: Vec<String> = cells[..=deepest]
            .iter()
            .enumerate()
            .map(|(i, c)| {
                c.clone()
                    .or_else(|| last.get(i).cloned())
                    .unwrap_or_default()
            })
            .collect();
        let same = way.iter().zip(&last).take_while(|(a, b)| a == b).count();
        for depth in same..way.len() {
            out.push(way[..=depth].to_vec());
        }
        last = way;
    }
    out
}

/// Reads what the chart looks like, if it is one whose data can be changed.
pub fn read(root: &Element, most: usize) -> Option<Old> {
    let one = series(root)?;
    let kind = match one.attr("layoutId")? {
        "sunburst" => TreeKind::Sunburst,
        "treemap" => TreeKind::Treemap,
        _ => return None,
    };
    let parts = parts(root, most);
    let mut colors = HashMap::new();
    let mut separator = None;
    for point in one.children_named(NS_CX, "dataPt") {
        let look = cx(point, "spPr");
        separator = separator.or_else(|| {
            look.and_then(|s| s.path(ns::A, &["ln", "solidFill"]))
                .and_then(Color::parse_child)
        });
        if let Some(part) = point
            .attr("idx")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| parts.get(i))
            && let Some(color) = look
                .and_then(|s| s.child(ns::A, "solidFill"))
                .and_then(Color::parse_child)
        {
            colors.insert(part.clone(), color);
        }
    }
    let shown = cx(one, "dataLabels").map_or((false, false), |l| {
        let says = |what| {
            cx(l, "visibility")
                .and_then(|v| v.attr(what))
                .is_some_and(|v| matches!(v, "1" | "true"))
        };
        (says("categoryName"), says("value"))
    });
    let title = root.path(NS_CX, &["chart", "title"]);
    let mut ink = None;
    if let Some(title) = title {
        title.walk(&mut |e| {
            if ink.is_none() && e.is(ns::A, "rPr") {
                ink = e.child(ns::A, "solidFill").and_then(Color::parse_child);
            }
        });
    }
    Some(Old {
        kind,
        title: self::title(root),
        shown,
        each: !parts.is_empty() && colors.len() == parts.len(),
        colors,
        separator,
        ink,
        format: root.path(NS_CX, &["chartData", "data"]).and_then(format_of),
        labels: one
            .path(NS_CX, &["dataLabels", "numFmt"])
            .filter(|f| !matches!(f.attr("sourceLinked"), Some("1" | "true")))
            .and_then(|f| usable(f.attr("formatCode"))),
    })
}

impl Old {
    /// The chart with the new data, as if it was asked for anew.
    pub fn element(&self, tree: &[TreeNode], title: Option<&str>) -> ChartEl {
        let (names, values) = self.shown;
        ChartEl {
            kind: match self.kind {
                TreeKind::Sunburst => ChartKind::Sunburst,
                TreeKind::Treemap => ChartKind::Treemap,
            },
            title: title.map(str::to_owned).or_else(|| self.title.clone()),
            tree: tree.to_vec(),
            labels: Labels(
                values.then(|| LabelSpec {
                    format: self.labels.clone().or_else(|| self.format.clone()),
                    ..LabelSpec::default()
                }),
                // Nothing is shown.
                !names && !values,
            ),
            // New branches take what the old ones left over.
            ..ChartEl::default()
        }
    }

    /// The colours of the theme the branches of the chart have.
    pub fn taken(&self) -> HashSet<ColorBase> {
        let first = self.colors.iter().filter(|(way, _)| way.len() == 1);
        first.map(|(_, c)| c.base).collect()
    }
}

/// Another title in the look of the old one.
pub fn set_title(root: &mut Element, text: &str) -> Result<(), Wrong> {
    if let Some(title) = root
        .child_mut(NS_CX, "chart")
        .and_then(|e| e.child_mut(NS_CX, "title"))
    {
        let rich = title
            .child_mut(NS_CX, "tx")
            .and_then(|e| e.child_mut(NS_CX, "rich"));
        if rich.is_some_and(|r| crate::rework::set_run(r, text)) {
            return Ok(());
        }
        // PowerPoint keeps the text apart from its look, and once more there.
        if let Some(value) = title
            .child_mut(NS_CX, "tx")
            .and_then(|e| e.child_mut(NS_CX, "txData"))
            .and_then(|e| e.child_mut(NS_CX, "v"))
        {
            value.children = vec![Node::Text(text.to_owned())];
            if let Some(look) = title.child_mut(NS_CX, "txPr") {
                crate::rework::set_run(look, text);
            }
            return Ok(());
        }
    }
    Err((
        "/title".into(),
        "the chart has no title of its own that could be changed".into(),
        None,
    ))
}

/// Takes the data, the colours and the labels from a chart that was just
/// made; `rel` is the relationship to the new workbook.
pub fn put(root: &mut Element, old: &Old, new: &Element, rel: &str) -> Result<(), Wrong> {
    let fail = || {
        (
            String::new(),
            "the chart cannot be read".to_owned(),
            None::<&'static str>,
        )
    };
    let mut data = cx(new, "chartData").ok_or_else(fail)?.clone();
    if let Some(book) = data.child_mut(NS_CX, "externalData") {
        for a in book.attrs.iter_mut().filter(|a| a.name == "r:id") {
            rel.clone_into(&mut a.value);
        }
    }
    if let Some(format) = &old.format
        && let Some(level) = data
            .child_mut(NS_CX, "data")
            .and_then(|d| d.child_mut(NS_CX, "numDim"))
            .and_then(|d| d.child_mut(NS_CX, "lvl"))
    {
        level.set_attr("formatCode", format.clone());
    }
    let made = series(new).ok_or_else(fail)?;
    let place = root
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.is(NS_CX, "chartData")))
        .ok_or_else(fail)?;
    let one = series_mut(root).ok_or_else(fail)?;
    let id = data
        .child(NS_CX, "data")
        .and_then(|d| d.attr("id"))
        .unwrap_or("0")
        .to_owned();
    if let Some(e) = one.child_mut(NS_CX, "dataId") {
        e.set_attr("val", id);
    }
    if let Some(name) = cx(made, "tx")
        && let Some(e) = one.child_mut(NS_CX, "tx")
    {
        *e = name.clone();
    }
    // Colours and labels of single parts belong to the old parts. A chart
    // that left them to its style still does.
    let mine = |e: &Element| e.is(NS_CX, "dataPt");
    let at = one
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if mine(e)));
    one.children
        .retain(|n| !matches!(n, Node::Element(e) if mine(e)));
    if let Some(at) = at.filter(|_| old.each) {
        let points = made.elements().filter(|e| mine(e)).cloned();
        one.children.splice(at..at, points.map(Node::Element));
    }
    if let Some(labels) = one.child_mut(NS_CX, "dataLabels") {
        match cx(made, "dataLabels") {
            Some(new) if old.each => *labels = new.clone(),
            _ => labels.children.retain(|n| {
                !matches!(n, Node::Element(e)
                    if e.is(NS_CX, "dataLabel") || e.is(NS_CX, "dataLabelHidden"))
            }),
        }
    }
    root.children[place] = Node::Element(data);
    Ok(())
}

/// The chart part of a chart that was just made, and its workbook.
pub fn parts_of(
    chart: &TreeChart,
    limits: &kheru_ooxml::Limits,
) -> Result<(Element, Vec<u8>), String> {
    let xml = chart.to_xml("rId1").map_err(|e| e.to_string())?;
    let root = kheru_ooxml::xml::parse(xml.as_bytes(), limits).map_err(|e| e.to_string())?;
    let book = chart.workbook().map_err(|e| e.to_string())?;
    Ok((root, book))
}

/// A chart of the kinds PowerPoint has since 2016 that shows rows of values:
/// a waterfall, a funnel, a histogram, a pareto chart or a box plot.
pub struct Rows {
    kind: ChartKind,
    categories: Vec<String>,
    /// The series that are seen: each with its name, its values and the
    /// number of its data.
    series: Vec<(String, Vec<Option<f64>>, String)>,
    /// The format of the numbers of each.
    formats: Vec<Option<String>>,
    /// The rows of a waterfall that are totals.
    totals: Vec<usize>,
    color: Option<Color>,
}

fn is_hidden(series: &Element) -> bool {
    matches!(series.attr("hidden"), Some("1" | "true"))
}

/// The points of one level of a dimension, by their number.
fn level(dim: &Element, most: usize) -> BTreeMap<usize, String> {
    let points = cx(dim, "lvl").into_iter();
    points
        .flat_map(|l| l.children_named(NS_CX, "pt").take(most))
        .filter_map(|p| Some((p.attr("idx")?.parse::<usize>().ok()?, p.text())))
        .filter(|(i, _)| *i < most)
        .collect()
}

/// Reads the rows of such a chart, or says why they cannot be changed.
pub fn rows(root: &Element, most: usize) -> Result<Rows, Wrong> {
    let no = |message: &str| Err((String::new(), message.to_owned(), None));
    let Some(region) = root.path(NS_CX, &["chart", "plotArea", "plotAreaRegion"]) else {
        return no("the chart cannot be read");
    };
    let seen: Vec<&Element> = region
        .children_named(NS_CX, "series")
        .filter(|s| !is_hidden(s))
        .collect();
    let of = |name: &str| seen.iter().any(|s| s.attr("layoutId") == Some(name));
    let Some(first) = seen.iter().find(|s| cx(s, "dataId").is_some()) else {
        return no("the chart has no series");
    };
    let layout = |name: &str| cx(first, "layoutPr").and_then(|l| cx(l, name));
    let kind = match first.attr("layoutId") {
        Some("waterfall") => ChartKind::Waterfall,
        Some("funnel") => ChartKind::Funnel,
        Some("boxWhisker") => ChartKind::BoxPlot,
        Some("clusteredColumn") if of("paretoLine") && layout("binning").is_none() => {
            ChartKind::Pareto
        }
        Some("clusteredColumn") => ChartKind::Histogram,
        Some("regionMap") => {
            return no("a map needs data from the web, which Kheru does not fetch");
        }
        _ => return no("the chart is of a kind Kheru does not know"),
    };
    let data = |id: &str| {
        cx(root, "chartData")?
            .children_named(NS_CX, "data")
            .find(|d| d.attr("id") == Some(id))
    };
    let mut categories = Vec::new();
    let (mut series, mut formats) = (Vec::new(), Vec::new());
    for one in seen.iter().filter(|s| cx(s, "dataId").is_some()) {
        let id = cx(one, "dataId").and_then(|d| d.attr("val")).unwrap_or("0");
        let Some(held) = data(id) else {
            return no("the chart names data it does not hold");
        };
        if let Some(names) = cx(held, "strDim")
            && categories.is_empty()
        {
            if names.children_named(NS_CX, "lvl").count() > 1 {
                return no("the categories of the chart have several levels");
            }
            let points = level(names, most);
            let long = points.keys().next_back().map_or(0, |i| i + 1);
            categories = vec![String::new(); long];
            for (i, name) in points {
                categories[i] = name;
            }
        }
        let points = cx(held, "numDim").map_or_else(BTreeMap::new, |d| level(d, most));
        let long = points.keys().next_back().map_or(0, |i| i + 1);
        let mut values = vec![None; long];
        for (i, v) in points {
            values[i] = v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        }
        let name = one.path(NS_CX, &["tx", "txData", "v"]);
        let name = name.map(Element::text).unwrap_or_default();
        series.push((name, values, id.to_owned()));
        formats.push(format_of(held));
    }
    let totals = layout("subtotals")
        .into_iter()
        .flat_map(|s| s.children_named(NS_CX, "idx"))
        .filter_map(|i| i.attr("val")?.parse().ok())
        .collect();
    let color = first
        .path(NS_CX, &["spPr"])
        .and_then(|s| s.child(ns::A, "solidFill"))
        .and_then(Color::parse_child);
    Ok(Rows {
        kind,
        categories,
        series,
        formats,
        totals,
        color,
    })
}

impl Rows {
    /// The names of the series, and how many categories there are.
    pub fn legend(self) -> (Vec<String>, Option<u32>) {
        let names = self.series.into_iter().map(|s| s.0).collect();
        (names, u32::try_from(self.categories.len()).ok())
    }

    /// Lays the new data over the old.
    pub fn update(&mut self, data: &ChartData, most: &crate::rework::Most) -> Result<(), Wrong> {
        let wrong = |at: &str, message: String, hint| Err((at.to_owned(), message, hint));
        let old = self.length();
        if let Some(given) = &data.series {
            if given.len() != self.series.len() {
                return wrong(
                    "/series",
                    format!(
                        "the chart has {} series and keeps that number; {} are given",
                        self.series.len(),
                        given.len()
                    ),
                    Some("leave one as it is with {}"),
                );
            }
            for (i, (one, new)) in self.series.iter_mut().zip(given).enumerate() {
                if new.x.is_some() || new.sizes.is_some() {
                    return wrong(
                        &format!("/series/{i}"),
                        "only scatter and bubble charts take \"x\" and \"sizes\"".into(),
                        None,
                    );
                }
                if let Some(name) = &new.name {
                    one.0.clone_from(name);
                }
                if let Some(values) = &new.values {
                    one.1.clone_from(values);
                }
            }
        }
        if let Some(names) = &data.categories {
            self.categories.clone_from(names);
        }
        let long = self.series.iter().map(|s| s.1.len()).max().unwrap_or(0);
        if long == 0 || self.series.iter().any(|s| s.1.iter().all(Option::is_none)) {
            return wrong("/series", "a series has no values".into(), None);
        }
        if long.saturating_mul(self.series.len()) > most.points {
            return wrong(
                "",
                format!("the chart has more than {} values", most.points),
                None,
            );
        }
        let label = |t: &str| t.chars().count() > most.label;
        if self.categories.iter().any(|c| label(c)) || self.series.iter().any(|s| label(&s.0)) {
            return wrong(
                "",
                format!(
                    "the name of a category or a series has up to {} characters",
                    most.label
                ),
                None,
            );
        }
        // A histogram counts values that have no names.
        if !self.categories.is_empty() && self.categories.len() != long {
            return wrong(
                "/categories",
                format!(
                    "there are {} categories and {long} values",
                    self.categories.len()
                ),
                Some("give as many \"categories\" as each series has \"values\""),
            );
        }
        let now = self.length();
        if now < old {
            self.totals.retain(|i| *i < now);
        }
        Ok(())
    }

    /// How many rows there are.
    pub fn length(&self) -> usize {
        let values = self.series.iter().map(|s| s.1.len()).max().unwrap_or(0);
        values.max(self.categories.len())
    }

    /// How many values there are.
    pub fn points(&self) -> usize {
        self.length().saturating_mul(self.series.len())
    }

    /// Writes the rows into the chart and returns its workbook.
    pub fn put(&self, root: &mut Element, rel: &str) -> Result<Vec<u8>, String> {
        use kheru_ooxml::workbook::{Book, CellValue, column_name, number, write_book};
        use kheru_ooxml::xml::XmlWriter;
        let n = self.length();
        let shift = usize::from(!self.categories.is_empty());
        let mut head = vec![CellValue::Empty; shift];
        let named = self.series.iter().map(|s| CellValue::Text(s.0.clone()));
        head.extend(named);
        let mut book = vec![head];
        for i in 0..n {
            let mut row: Vec<CellValue> = self
                .categories
                .get(i)
                .map(|c| CellValue::Text(c.clone()))
                .into_iter()
                .collect();
            row.extend(self.series.iter().map(|s| {
                let value = s.1.get(i).copied().flatten();
                value.map_or(CellValue::Empty, CellValue::Number)
            }));
            book.push(row);
        }
        let mut w = XmlWriter::document();
        w.start("cx:chartData")
            .attr("xmlns:cx", NS_CX)
            .attr("xmlns:r", ns::R);
        w.start("cx:externalData")
            .attr("r:id", rel)
            .attr("cx:autoUpdate", 0)
            .end();
        for (at, (_, values, id)) in self.series.iter().enumerate() {
            w.start("cx:data").attr("id", id);
            if shift > 0 {
                w.start("cx:strDim").attr("type", "cat");
                w.text_elem("cx:f", &format!("Sheet1!$A$2:$A${}", n + 1));
                w.start("cx:lvl").attr("ptCount", n);
                for (i, name) in self.categories.iter().enumerate() {
                    w.start("cx:pt").attr("idx", i).text(name).end();
                }
                w.end();
                w.end();
            }
            let column = column_name(at + shift);
            w.start("cx:numDim").attr("type", "val");
            w.text_elem("cx:f", &format!("Sheet1!${column}$2:${column}${}", n + 1));
            w.start("cx:lvl").attr("ptCount", n).attr(
                "formatCode",
                self.formats[at].as_deref().unwrap_or("General"),
            );
            for (i, value) in values.iter().enumerate() {
                if let Some(v) = value.filter(|v| v.is_finite()) {
                    w.start("cx:pt").attr("idx", i).text(&number(v)).end();
                }
            }
            w.end();
            w.end();
            w.end();
        }
        w.end();
        let limits = kheru_ooxml::Limits::default();
        let data =
            kheru_ooxml::xml::parse(w.finish().as_bytes(), &limits).map_err(|e| e.to_string())?;
        for e in root.elements_mut().filter(|e| e.is(NS_CX, "chartData")) {
            *e = data.clone();
        }
        let region = root
            .child_mut(NS_CX, "chart")
            .and_then(|e| e.child_mut(NS_CX, "plotArea"))
            .and_then(|e| e.child_mut(NS_CX, "plotAreaRegion"))
            .ok_or("the chart cannot be read")?;
        // Series nobody sees would keep the old numbers.
        region
            .children
            .retain(|c| !matches!(c, Node::Element(e) if e.is(NS_CX, "series") && is_hidden(e)));
        let held = region
            .elements_mut()
            .filter(|s| s.is(NS_CX, "series") && cx(s, "dataId").is_some());
        for (at, (one, (name, ..))) in held.zip(&self.series).enumerate() {
            if let Some(text) = one
                .child_mut(NS_CX, "tx")
                .and_then(|t| t.child_mut(NS_CX, "txData"))
            {
                for e in text.elements_mut() {
                    let new = match e.local() {
                        "f" => format!("Sheet1!${}$1", column_name(at + shift)),
                        "v" => name.clone(),
                        _ => continue,
                    };
                    e.children = vec![Node::Text(new)];
                }
            }
            forget(one, n, 0);
        }
        let mut formats = vec![String::new(); shift];
        formats.extend(self.formats.iter().map(|f| f.clone().unwrap_or_default()));
        write_book(&Book {
            rows: book,
            formats,
            ..Book::default()
        })
        .map_err(|e| e.to_string())
    }

    /// A chart of Kheru that shows the same, for programs that do not know
    /// the kind.
    pub fn element(&self, title: Option<String>) -> ChartEl {
        let one = |name: &str, values: &[Option<f64>]| SeriesSpec {
            name: name.to_owned(),
            values: values.to_vec(),
            color: self.color.map(crate::values::Paint),
            ..SeriesSpec::default()
        };
        let mut e = ChartEl {
            kind: self.kind,
            title,
            categories: self.categories.clone(),
            ..ChartEl::default()
        };
        let Some((name, values, _)) = self.series.first() else {
            return e;
        };
        if let Some(format) = &self.formats[0]
            && matches!(self.kind, ChartKind::Waterfall | ChartKind::Funnel)
        {
            let spec = LabelSpec {
                format: Some(format.clone()),
                ..LabelSpec::default()
            };
            e.labels = Labels(Some(spec), false);
        }
        match self.kind {
            ChartKind::Waterfall => {
                let name = |i: &usize| self.categories.get(*i).cloned();
                e.totals = self.totals.iter().filter_map(name).collect();
                e.series = vec![one(name_or(&self.series[0].0), values)];
            }
            ChartKind::Pareto if !self.categories.is_empty() => {
                // Rows of one category are added up.
                let (names, sums) = self.grouped(values);
                let sums: Vec<Option<f64>> = sums
                    .iter()
                    .map(|v| Some(v.iter().flatten().sum()))
                    .collect();
                e.categories = names;
                e.series = vec![one(name, &sums)];
            }
            ChartKind::BoxPlot => {
                let mut samples = Vec::new();
                e.categories = Vec::new();
                for (name, values, _) in &self.series {
                    if self.categories.is_empty() {
                        e.categories.push(name.clone());
                        samples.push(values.clone());
                        continue;
                    }
                    let (names, groups) = self.grouped(values);
                    let several = self.series.len() > 1;
                    e.categories
                        .extend(names.into_iter().map(|n| match several {
                            true => format!("{n}, {name}"),
                            false => n,
                        }));
                    samples.extend(groups);
                }
                e.series = vec![SeriesSpec {
                    samples,
                    ..one(name, &[])
                }];
            }
            ChartKind::Histogram => {
                e.categories = Vec::new();
                e.series = vec![one(name, values)];
            }
            _ => e.series = vec![one(name, values)],
        }
        e
    }

    /// The values of each category, in the order the categories appear.
    fn grouped(&self, values: &[Option<f64>]) -> (Vec<String>, Vec<Vec<Option<f64>>>) {
        let mut places: HashMap<&str, usize> = HashMap::new();
        let (mut names, mut groups) = (Vec::new(), Vec::<Vec<Option<f64>>>::new());
        for (name, value) in self.categories.iter().zip(values) {
            let at = *places.entry(name).or_insert_with(|| {
                names.push(name.clone());
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[at].push(*value);
        }
        (names, groups)
    }
}

fn name_or(name: &str) -> &str {
    if name.trim().is_empty() {
        "Value"
    } else {
        name
    }
}

/// Takes out what is said about single points from number `from` on.
fn forget(e: &mut Element, from: usize, depth: usize) {
    if depth > 3 {
        return;
    }
    e.children.retain(|c| {
        let Node::Element(c) = c else { return true };
        let key = match c.local() {
            "dataPt" | "dataLabel" | "dataLabelHidden" => "idx",
            "idx" => "val",
            _ => return true,
        };
        c.attr(key)
            .and_then(|i| i.parse::<usize>().ok())
            .is_none_or(|i| i < from)
    });
    for child in e.elements_mut() {
        forget(child, from, depth + 1);
    }
}

/// The title of a chart of this form.
pub fn title(root: &Element) -> Option<String> {
    let title = root.path(NS_CX, &["chart", "title"])?;
    let mut text = String::new();
    title.walk(&mut |e| {
        if e.is(ns::A, "t") {
            text.push_str(&e.text());
        }
    });
    Some(text).filter(|t| !t.trim().is_empty())
}
