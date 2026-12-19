//! New data for charts and tables that a file already holds. How they look
//! stays; what they show is exchanged.

use std::collections::BTreeSet;

use kheru_ooxml::ns;
use kheru_ooxml::workbook::{self, CellValue, SHEET_NAME, column_name, number};
use kheru_ooxml::xml::{Attr, Element, Node};

use crate::format::Date;
use crate::model::{ChartData, SeriesData};

/// What is wrong: where below the change, what, and what helps.
pub type Wrong = (String, String, Option<&'static str>);

fn wrong<T>(at: &str, message: impl Into<String>, hint: Option<&'static str>) -> Result<T, Wrong> {
    Err((at.to_owned(), message.into(), hint))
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
    /// The rows of its workbook.
    pub sheet: Vec<Vec<CellValue>>,
    /// Values it shows now.
    pub points: usize,
    /// What did not stay, in words.
    pub lost: Vec<&'static str>,
}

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
}

fn c<'e>(e: &'e Element, name: &str) -> Option<&'e Element> {
    e.child(ns::C, name)
}

fn val<'e>(e: &'e Element, name: &str) -> Option<&'e str> {
    c(e, name)?.attr("val")
}

/// The points a chart remembers below an element, and their format.
fn points(el: Option<&Element>, most: usize) -> (Vec<Option<String>>, String) {
    let mut out: Vec<Option<String>> = Vec::new();
    let mut format = "General".to_owned();
    let Some(el) = el else { return (out, format) };
    el.walk(&mut |e| {
        if !e.is(ns::C, "numCache")
            && !e.is(ns::C, "strCache")
            && !e.is(ns::C, "numLit")
            && !e.is(ns::C, "strLit")
        {
            return;
        }
        if let Some(f) = c(e, "formatCode") {
            format = f.text().chars().take(200).collect();
        }
        let count = val(e, "ptCount")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            .min(most);
        if out.len() < count {
            out.resize(count, None);
        }
        for pt in e.children_named(ns::C, "pt") {
            let Some(i) = pt
                .attr("idx")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|i| *i < most)
            else {
                continue;
            };
            if out.len() <= i {
                out.resize(i + 1, None);
            }
            out[i] = c(pt, "v").map(Element::text);
        }
    });
    (out, format)
}

fn numbers(el: Option<&Element>, most: usize) -> (Vec<Option<f64>>, String) {
    let (texts, format) = points(el, most);
    let read = |t: Option<String>| t?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    (texts.into_iter().map(read).collect(), format)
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

/// A series that looks like another one, but in the next colour.
fn another(like: &Element, index: usize) -> Element {
    let mut new = like.clone();
    new.children.retain(|n| match n {
        Node::Element(e) => !matches!(e.local(), "dPt" | "extLst" | "errBars" | "trendline"),
        Node::Text(_) => true,
    });
    for (name, value) in [("idx", index), ("order", index)] {
        if let Some(e) = new.child_mut(ns::C, name) {
            e.set_attr("val", value.to_string());
        }
    }
    if let Some(old) = main_fill(like) {
        let mut color = Element::new("a:schemeClr", ns::A);
        color.attrs.push(Attr {
            name: "xmlns:a".into(),
            ns: None,
            value: ns::A.into(),
        });
        color.set_attr("val", format!("accent{}", index % 6 + 1));
        let mut fill = old.clone();
        fill.children = vec![Node::Element(color)];
        recolour(&mut new, &old, &fill);
    }
    new
}

/// Takes the data of a chart apart, lays the new data over it and writes it
/// back, together with what its workbook has to hold.
pub fn chart(root: &mut Element, data: &ChartData, most: &Most) -> Result<Reworked, Wrong> {
    if !root.is(ns::C, "chartSpace") {
        return wrong("", "it is not a chart Kheru can read", None);
    }
    if c(root, "pivotSource").is_some() {
        return wrong(
            "",
            "the chart shows a pivot table, whose data cannot be changed",
            None,
        );
    }
    let make = Maker {
        prefix: root
            .name
            .rsplit_once(':')
            .map_or(String::new(), |(p, _)| format!("{p}:")),
    };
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
            let name = c(ser, "tx").and_then(|t| {
                points(Some(t), 1)
                    .0
                    .into_iter()
                    .next()
                    .flatten()
                    .or_else(|| c(t, "v").map(Element::text))
            });
            let mut row = Row {
                name,
                ..Row::default()
            };
            let y = c(ser, "val").or_else(|| c(ser, "yVal"));
            if y.is_none() {
                return wrong("", "a series of the chart has no values", None);
            }
            (row.values, row.formats[0]) = numbers(y, most.points);
            (row.x, row.formats[1]) = numbers(c(ser, "xVal"), most.points);
            (row.sizes, row.formats[2]) = numbers(c(ser, "bubbleSize"), most.points);
            total += row.values.len() + row.x.len() + row.sizes.len();
            if total > most.points.saturating_mul(3) {
                return wrong(
                    "",
                    format!("the chart has more than {} values", most.points),
                    None,
                );
            }
            if let Some(cat) = c(ser, "cat")
                && matches!(names, Names::None)
            {
                stepped = c(cat, "multiLvlStrRef").is_some();
                names = if c(cat, "numRef").is_some() || c(cat, "numLit").is_some() {
                    let (mut n, f) = numbers(Some(cat), most.points);
                    if from_1904 && dates {
                        for v in n.iter_mut().flatten() {
                            *v += 1462.0;
                        }
                    }
                    Names::Numbers(n, f, dates)
                } else {
                    Names::Texts(points(Some(cat), most.points).0)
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

    // The new data over it.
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
                let days: Vec<Option<f64>> = new.iter().map(|t| serial(t)).collect();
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
    if !data.series.is_empty() {
        if data.series.len() > most.series {
            return wrong(
                "/series",
                format!("a chart has up to {} series", most.series),
                None,
            );
        }
        if pie && before == 1 && data.series.len() > 1 {
            return wrong("/series", "a pie shows one series", None);
        }
        for (i, new) in data.series.iter().enumerate() {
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
        rows.truncate(data.series.len());
    }
    // A series with fewer values than there are categories is written in the
    // file without those at the end; new data has to fit exactly.
    let count = names
        .len()
        .unwrap_or_else(|| rows.iter().map(|r| r.values.len()).max().unwrap_or(0));
    for (i, row) in rows.iter_mut().enumerate() {
        let at = format!("/series/{i}");
        let given = data.series.get(i);
        let have = row.values.len();
        if xy {
            for (key, list) in [("x", &row.x), ("sizes", &row.sizes)] {
                let needed = key == "x" && (!list.is_empty() || data.series.get(i).is_some())
                    || key == "sizes" && bubbles;
                if needed && list.len() != have && given.is_some() {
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
            let new = given.is_some_and(|g| g.values.is_some());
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
    }
    for row in &rows {
        let head = row.name.clone().map_or(CellValue::Empty, CellValue::Text);
        let mut add = |head: CellValue, values: &[Option<f64>]| {
            let mut column = vec![head];
            column.extend(values.iter().map(number_cell));
            columns.push(column);
            columns.len() - 1
        };
        let x = if xy {
            add(CellValue::Text("X".into()), &row.x)
        } else {
            0
        };
        let y = add(head, &row.values);
        let size = if bubbles {
            add(CellValue::Text("Size".into()), &row.sizes)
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
    let mut lost = Vec::new();
    let mut next = used.iter().max().map_or(0, |m| m.saturating_add(1));
    if next > 100_000 {
        next = rows.len();
    }
    if let Some(e) = root.child_mut(ns::C, "date1904") {
        e.set_attr("val", "0");
    }
    drop_stale(root);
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
                    if index < rows.len() {
                        kept.push(Node::Element(e));
                    }
                    index += 1;
                    // New series follow the last one of the file.
                    if index == before {
                        while index < rows.len() {
                            let Some(Node::Element(like)) = kept.last() else {
                                break;
                            };
                            let new = another(like, next);
                            next += 1;
                            index += 1;
                            kept.push(Node::Element(new));
                        }
                    }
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
    let all = area
        .elements_mut()
        .filter(|e| e.ns.as_ref() == ns::C)
        .flat_map(|p| p.elements_mut().filter(|e| e.is(ns::C, "ser")));
    for ((ser, row), (x, y, size)) in all.zip(&rows).zip(&places) {
        let n = row.values.len();
        let beyond = |e: &Element| {
            val(e, "idx")
                .and_then(|v| v.parse::<usize>().ok())
                .is_some_and(|i| i >= n)
        };
        let mut errors = false;
        ser.children.retain(|node| match node {
            Node::Element(e) if e.is(ns::C, "dPt") => !beyond(e),
            Node::Element(e) if e.is(ns::C, "errBars") => {
                let own = val(e, "errValType") == Some("cust");
                errors |= own;
                !own
            }
            _ => true,
        });
        if errors && !lost.contains(&"error bars with values of their own") {
            lost.push("error bars with values of their own");
        }
        if let Some(labels) = ser.child_mut(ns::C, "dLbls") {
            labels.children.retain(
                |node| !matches!(node, Node::Element(e) if e.is(ns::C, "dLbl") && beyond(e)),
            );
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
    if let Some(title) = &data.title {
        set_title(root, title)?;
    }
    Ok(Reworked {
        sheet,
        points: shown_points,
        lost,
    })
}

/// Another title for a chart that has one, in the format of the old one.
fn set_title(root: &mut Element, text: &str) -> Result<(), Wrong> {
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
    let mut first = true;
    rich.children.retain(|n| match n {
        Node::Element(e) if e.is(ns::A, "p") => std::mem::take(&mut first),
        _ => true,
    });
    let Some(para) = rich.child_mut(ns::A, "p") else {
        return wrong("/title", "the title of the chart cannot be read", None);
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
    Ok(())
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
pub fn book(sheet: &[Vec<CellValue>]) -> Result<Vec<u8>, String> {
    workbook::write(sheet).map_err(|e| e.to_string())
}

/// Where the rows of a table lie: how many at the top name the columns and
/// how many at the bottom hold totals.
pub struct Zones {
    /// Rows at the top.
    pub head: usize,
    /// Rows at the bottom.
    pub foot: usize,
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
    let zones = Zones {
        head: if wanted.header > 0 {
            wanted.header
        } else {
            usize::from(is_on(table, "firstRow"))
        },
        foot: if wanted.footer > 0 {
            wanted.footer
        } else {
            usize::from(is_on(table, "lastRow"))
        },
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
            None => vec![None; closing.len()],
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
    Ok((zones, fresh))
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
