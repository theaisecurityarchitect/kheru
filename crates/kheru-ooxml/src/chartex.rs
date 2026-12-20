//! Charts of parts within parts: sunbursts and treemaps.
//!
//! They belong to the kinds PowerPoint got in 2016, which are written in a
//! part of another form than older charts. A program that does not know the
//! form shows nothing at all, so whoever puts such a chart on a slide gives
//! those programs something else to draw.

use crate::color::Color;
use crate::drawing::Line;
use crate::error::{Error, Result};
use crate::ns;
use crate::opc::Package;
use crate::text::RunProps;
use crate::workbook::{Book, CellValue, number, write_book};
use crate::xml::XmlWriter;

/// The namespace of these charts.
pub const NS_CX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
/// What a program has to know to draw a sunburst or a treemap.
pub const NS_NEEDED: &str = "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex";
/// The relationship from a slide to such a chart.
pub const REL: &str = "http://schemas.microsoft.com/office/2014/relationships/chartEx";
/// The content type of such a chart.
pub const CT: &str = "application/vnd.ms-office.chartex+xml";

const REL_STYLE: &str = "http://schemas.microsoft.com/office/2011/relationships/chartStyle";
const REL_COLORS: &str = "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle";
const CT_STYLE: &str = "application/vnd.ms-office.chartstyle+xml";
const CT_COLORS: &str = "application/vnd.ms-office.chartcolorstyle+xml";
const NS_CS: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";

/// The most levels a chart has.
pub const MAX_LEVELS: usize = 8;
/// The most parts a chart has, on all levels together.
pub const MAX_NODES: usize = 4000;

/// How the parts are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKind {
    /// Rings, the first level inside.
    Sunburst,
    /// Rectangles.
    Treemap,
}

impl TreeKind {
    fn layout(self) -> &'static str {
        match self {
            Self::Sunburst => "sunburst",
            Self::Treemap => "treemap",
        }
    }
}

/// A part of the whole. Those it is made of follow right after it, one level
/// further down.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The level, counting from 0.
    pub level: usize,
    /// The name.
    pub name: String,
    /// How large the part is, if it is not made of others.
    pub value: Option<f64>,
    /// The colour.
    pub color: Color,
    /// Whether it has a label.
    pub label: bool,
    /// How its label is written, if not like the others. PowerPoint breaks
    /// the lines of such a label wrongly, and leaves it out where the
    /// others hold values and the part is made of parts: it is then written
    /// like the others.
    pub look: Option<RunProps>,
}

/// A sunburst or a treemap.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeChart {
    /// How the parts are drawn.
    pub kind: TreeKind,
    /// A title inside the chart.
    pub title: Option<String>,
    /// How the title is written.
    pub title_look: RunProps,
    /// What the values are, as the workbook names them.
    pub value_name: String,
    /// The parts, each before those it is made of.
    pub nodes: Vec<Node>,
    /// Whether the labels hold the names.
    pub names: bool,
    /// Whether the labels hold the values.
    pub values: bool,
    /// The format of the values in labels.
    pub number_format: Option<String>,
    /// How the labels are written.
    pub text: RunProps,
    /// The line between the parts.
    pub separator: Line,
}

/// Text of one look, as these charts hold it.
fn rich(w: &mut XmlWriter, tag: &str, look: &RunProps, text: Option<&str>, wrap: bool) {
    w.start(tag);
    w.start("a:bodyPr");
    if !wrap {
        w.attr("wrap", "none");
    }
    w.end();
    w.start("a:lstStyle").end();
    w.start("a:p");
    w.start("a:pPr");
    look.write(w, "a:defRPr");
    w.end();
    if let Some(text) = text {
        w.start("a:r");
        look.write(w, "a:rPr");
        w.text_elem("a:t", text);
        w.end();
    } else {
        look.write(w, "a:endParaRPr");
    }
    w.end();
    w.end();
}

/// A number format that means the same on every computer. In these charts
/// PowerPoint reads the point and the comma of a format as the language of
/// the computer has them: a German one shows 12 as "12,0" with `#,##0`. So
/// groups of thousands are left out, and a format with places after the
/// point is none: the numbers are then shown as they are.
pub fn format_for_all(format: &str) -> Option<String> {
    let plain = format.replace("#,##", "");
    let usual = plain.is_empty() || plain == "0" || plain.eq_ignore_ascii_case("general");
    (!usual && !plain.contains(['.', ','])).then_some(plain)
}

impl TreeChart {
    /// Says what keeps the chart from being written.
    pub fn check(&self) -> Result<()> {
        let bad = |why: &str| Err(Error::Invalid(why.to_owned()));
        if self.nodes.is_empty() {
            return bad("the chart has no parts");
        }
        if self.nodes.len() > MAX_NODES {
            return bad("the chart has too many parts");
        }
        let mut before: Option<&Node> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            let deepest = before.map_or(0, |b| b.level + 1);
            if node.level > deepest || node.level >= MAX_LEVELS {
                return bad("a part of the chart stands on a level that does not exist");
            }
            let made = self.nodes.get(i + 1).is_some_and(|n| n.level > node.level);
            match node.value {
                Some(_) if made => return bad("a part made of others has a value of its own"),
                Some(v) if !v.is_finite() || v < 0.0 => {
                    return bad("the size of a part is not a number from zero on");
                }
                None if !made => return bad("a part of the chart has no value"),
                _ => {}
            }
            before = Some(node);
        }
        Ok(())
    }

    /// How many levels there are.
    pub fn levels(&self) -> usize {
        self.nodes.iter().map(|n| n.level + 1).max().unwrap_or(0)
    }

    /// One row for each part that is not made of others: the names that lead
    /// to it and its value.
    fn rows(&self) -> Vec<(Vec<&str>, f64)> {
        let mut way: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for node in &self.nodes {
            way.truncate(node.level);
            way.push(&node.name);
            if let Some(v) = node.value {
                out.push((way.clone(), v));
            }
        }
        out
    }

    /// The workbook the chart takes its data from.
    pub fn workbook(&self) -> Result<Vec<u8>> {
        let levels = self.levels();
        let mut head: Vec<CellValue> = (1..=levels)
            .map(|n| CellValue::Text(format!("Level {n}")))
            .collect();
        head.push(CellValue::Text(self.value_name.clone()));
        let mut rows = vec![head];
        for (way, value) in self.rows() {
            let mut cells: Vec<CellValue> = way
                .iter()
                .map(|n| CellValue::Text((*n).to_owned()))
                .collect();
            cells.resize(levels, CellValue::Empty);
            cells.push(CellValue::Number(value));
            rows.push(cells);
        }
        let mut formats = vec![String::new(); levels];
        formats.push(self.number_format.clone().unwrap_or_default());
        write_book(&Book {
            rows,
            formats,
            ..Book::default()
        })
    }

    /// The names and values, as the chart part keeps them.
    fn write_data(&self, w: &mut XmlWriter) {
        let rows = self.rows();
        let (n, levels) = (rows.len(), self.levels());
        let last = crate::workbook::column_name(levels - 1);
        let values = crate::workbook::column_name(levels);
        w.start("cx:data").attr("id", 0);
        w.start("cx:strDim").attr("type", "cat");
        w.text_elem("cx:f", &format!("Sheet1!$A$2:${last}${}", n + 1));
        // The level furthest down stands first.
        for level in (0..levels).rev() {
            w.start("cx:lvl").attr("ptCount", n);
            for (i, (way, _)) in rows.iter().enumerate() {
                if let Some(name) = way.get(level) {
                    w.start("cx:pt").attr("idx", i).text(name).end();
                }
            }
            w.end();
        }
        w.end();
        w.start("cx:numDim").attr("type", "size");
        w.text_elem("cx:f", &format!("Sheet1!${values}$2:${values}${}", n + 1));
        w.start("cx:lvl")
            .attr("ptCount", n)
            .attr("formatCode", "General");
        for (i, (_, v)) in rows.iter().enumerate() {
            w.start("cx:pt").attr("idx", i).text(&number(*v)).end();
        }
        w.end();
        w.end();
        w.end();
    }

    /// The colours of the parts and their labels. PowerPoint counts the
    /// parts as they are listed here.
    fn write_looks(&self, w: &mut XmlWriter) {
        for (i, node) in self.nodes.iter().enumerate() {
            w.start("cx:dataPt").attr("idx", i);
            w.start("cx:spPr");
            node.color.write_solid(w);
            self.separator.write(w, "a:ln");
            w.end();
            w.end();
        }
        if !self.names && !self.values {
            return;
        }
        let place = match self.kind {
            TreeKind::Sunburst => "ctr",
            TreeKind::Treemap => "inEnd",
        };
        let seen = |w: &mut XmlWriter| {
            w.start("cx:visibility")
                .attr("seriesName", 0)
                .attr("categoryName", u8::from(self.names))
                .attr("value", u8::from(self.values))
                .end();
            // With a line end here PowerPoint leaves labels out.
            if self.names && self.values {
                w.text_elem("cx:separator", ", ");
            }
        };
        let number_format = self
            .number_format
            .as_deref()
            .filter(|_| self.values)
            .and_then(format_for_all);
        let format = |w: &mut XmlWriter| {
            if let Some(f) = &number_format {
                w.start("cx:numFmt")
                    .attr("formatCode", f)
                    .attr("sourceLinked", 0)
                    .end();
            }
        };
        w.start("cx:dataLabels").attr("pos", place);
        format(w);
        rich(w, "cx:txPr", &self.text, None, true);
        seen(w);
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(look) = &node.look
                && node.label
                && (node.value.is_some() || !self.values)
            {
                w.start("cx:dataLabel").attr("idx", i).attr("pos", place);
                format(w);
                rich(w, "cx:txPr", look, None, self.values);
                seen(w);
                w.end();
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if !node.label {
                w.start("cx:dataLabelHidden").attr("idx", i).end();
            }
        }
        w.end();
    }

    /// The chart part, with the identifier of the relationship to the
    /// workbook.
    pub fn to_xml(&self, data_rel_id: &str) -> Result<String> {
        self.check()?;
        let mut w = XmlWriter::document();
        w.start("cx:chartSpace")
            .attr("xmlns:a", ns::A)
            .attr("xmlns:r", ns::R)
            .attr("xmlns:cx", NS_CX);
        w.start("cx:chartData");
        w.start("cx:externalData")
            .attr("r:id", data_rel_id)
            .attr("cx:autoUpdate", 0)
            .end();
        self.write_data(&mut w);
        w.end();
        w.start("cx:chart");
        if let Some(title) = &self.title {
            w.start("cx:title")
                .attr("pos", "t")
                .attr("align", "ctr")
                .attr("overlay", 0);
            w.start("cx:tx");
            rich(&mut w, "cx:rich", &self.title_look, Some(title), true);
            w.end();
            w.end();
        }
        w.start("cx:plotArea");
        w.start("cx:plotAreaRegion");
        w.start("cx:series")
            .attr("layoutId", self.kind.layout())
            .attr("uniqueId", "{5B0E2D4C-7A31-4C58-9E6F-2D81A4C3B710}");
        let values = crate::workbook::column_name(self.levels());
        w.start("cx:tx");
        w.start("cx:txData");
        w.text_elem("cx:f", &format!("Sheet1!${values}$1"));
        w.text_elem("cx:v", &self.value_name);
        w.end();
        w.end();
        self.write_looks(&mut w);
        w.start("cx:dataId").attr("val", 0).end();
        if self.kind == TreeKind::Treemap {
            w.start("cx:layoutPr");
            w.start("cx:parentLabelLayout").attr("val", "banner").end();
            w.end();
        }
        w.end();
        w.end();
        w.end();
        w.end();
        w.end();
        Ok(w.finish())
    }

    /// Puts the chart and what belongs to it into a package and returns the
    /// name of its part.
    pub fn add_to(&self, pkg: &mut Package, dir: &str) -> Result<String> {
        let name = pkg.free_name(&format!("{dir}/charts/chartEx"), ".xml");
        let xml = self.to_xml("rId1")?;
        pkg.put_xml(&name, CT, xml)?;
        let book = pkg.free_name(&format!("{dir}/embeddings/Microsoft_Excel_Sheet"), ".xlsx");
        pkg.put(&book, ns::ct::XLSX, self.workbook()?)?;
        let id = pkg.relate(&name, ns::rel::PACKAGE, &book);
        debug_assert_eq!(id, "rId1");
        // PowerPoint calls the file broken without these two.
        let style = pkg.free_name(&format!("{dir}/charts/style"), ".xml");
        pkg.put_xml(&style, CT_STYLE, style_part())?;
        pkg.relate(&name, REL_STYLE, &style);
        let colors = pkg.free_name(&format!("{dir}/charts/colors"), ".xml");
        pkg.put_xml(&colors, CT_COLORS, colors_part())?;
        pkg.relate(&name, REL_COLORS, &colors);
        Ok(name)
    }
}

/// What a style says something about, in the order it has to.
const STYLED: [&str; 31] = [
    "axisTitle",
    "categoryAxis",
    "chartArea",
    "dataLabel",
    "dataLabelCallout",
    "dataPoint",
    "dataPoint3D",
    "dataPointLine",
    "dataPointMarker",
    "dataPointMarkerLayout",
    "dataPointWireframe",
    "dataTable",
    "downBar",
    "dropLine",
    "errorBar",
    "floor",
    "gridlineMajor",
    "gridlineMinor",
    "hiLoLine",
    "leaderLine",
    "legend",
    "plotArea",
    "plotArea3D",
    "seriesAxis",
    "seriesLine",
    "title",
    "trendline",
    "trendlineLabel",
    "upBar",
    "valueAxis",
    "wall",
];

/// A style that leaves everything to the chart, except that parts somebody
/// adds later take the colours of the theme.
fn style_part() -> String {
    let mut w = XmlWriter::document();
    w.start("cs:chartStyle")
        .attr("xmlns:cs", NS_CS)
        .attr("xmlns:a", ns::A)
        .attr("id", 381);
    for what in STYLED {
        w.start(&format!("cs:{what}"));
        if what == "dataPointMarkerLayout" {
            w.attr("symbol", "circle").attr("size", 5).end();
            continue;
        }
        let point = what == "dataPoint";
        w.start("cs:lnRef").attr("idx", 0).end();
        w.start("cs:fillRef").attr("idx", 0);
        if point {
            w.start("cs:styleClr").attr("val", "auto").end();
        }
        w.end();
        w.start("cs:effectRef").attr("idx", 0).end();
        w.start("cs:fontRef").attr("idx", "minor").end();
        if point {
            w.start("cs:spPr");
            w.start("a:solidFill");
            w.start("a:schemeClr").attr("val", "phClr").end();
            w.end();
            w.end();
        }
        w.end();
    }
    w.end();
    w.finish()
}

/// The colours such parts take in turn.
fn colors_part() -> String {
    let mut w = XmlWriter::document();
    w.start("cs:colorStyle")
        .attr("xmlns:cs", NS_CS)
        .attr("xmlns:a", ns::A)
        .attr("meth", "cycle")
        .attr("id", 10);
    for n in 1..=6 {
        w.start("a:schemeClr")
            .attr("val", format_args!("accent{n}"))
            .end();
    }
    w.start("cs:variation").end();
    w.end();
    w.finish()
}

/// Writes the element that refers to such a chart from a slide.
pub fn write_reference(w: &mut XmlWriter, rel_id: &str) {
    w.start("cx:chart")
        .attr("xmlns:cx", NS_CX)
        .attr("xmlns:r", ns::R)
        .attr("r:id", rel_id)
        .end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Limits;
    use crate::xml::{Element, parse};

    fn node(level: usize, name: &str, value: Option<f64>) -> Node {
        Node {
            level,
            name: name.into(),
            value,
            color: Color::rgb(1, 2, 3),
            label: name != "Oslo",
            look: None,
        }
    }

    fn chart(nodes: Vec<Node>) -> TreeChart {
        TreeChart {
            kind: TreeKind::Sunburst,
            title: Some("Where & how".into()),
            title_look: RunProps::default(),
            value_name: "Sales".into(),
            nodes,
            names: true,
            values: true,
            number_format: Some("0.0".into()),
            text: RunProps::default(),
            separator: Line::none(),
        }
    }

    fn tree() -> Vec<Node> {
        vec![
            node(0, "North", None),
            node(1, "Norway", None),
            node(2, "Oslo", Some(3.0)),
            node(2, "Bergen", Some(2.0)),
            node(1, "Sweden", Some(4.5)),
            node(0, "South", Some(6.0)),
        ]
    }

    #[test]
    fn the_levels_stand_from_the_leaves_up() {
        let xml = chart(tree()).to_xml("rId1").unwrap();
        let root = parse(xml.as_bytes(), &Limits::default()).unwrap();
        let data = root.path(NS_CX, &["chartData", "data"]).unwrap();
        let names = data.child(NS_CX, "strDim").unwrap();
        let levels: Vec<Vec<String>> = names
            .children_named(NS_CX, "lvl")
            .map(|l| l.elements().map(Element::text).collect())
            .collect();
        assert_eq!(levels[0], ["Oslo", "Bergen"]);
        assert_eq!(levels[1], ["Norway", "Norway", "Sweden"]);
        assert_eq!(levels[2], ["North", "North", "North", "South"]);
        assert_eq!(names.elements().next().unwrap().text(), "Sheet1!$A$2:$C$5");
        let mut hidden = 0;
        root.walk(&mut |e| hidden += usize::from(e.local() == "dataLabelHidden"));
        assert_eq!(hidden, 1);
    }

    #[test]
    fn a_chart_brings_all_that_powerpoint_asks_for() {
        let mut pkg = Package::new();
        let name = chart(tree()).add_to(&mut pkg, "/ppt").unwrap();
        assert_eq!(name, "/ppt/charts/chartEx1.xml");
        assert_eq!(pkg.rels(&name).unwrap().len(), 3);
        let again = chart(tree()).add_to(&mut pkg, "/ppt").unwrap();
        assert_eq!(again, "/ppt/charts/chartEx2.xml");
        assert!(pkg.contains("/ppt/charts/style2.xml") && pkg.contains("/ppt/charts/colors2.xml"));
    }

    #[test]
    fn formats_mean_the_same_everywhere() {
        for (given, kept) in [
            ("#,##0", None),
            ("General", None),
            ("0.0", None),
            ("#,##0.00", None),
            ("#,##0 \"t\"", Some("0 \"t\"")),
            ("0%", Some("0%")),
        ] {
            assert_eq!(format_for_all(given).as_deref(), kept, "{given}");
        }
    }

    #[test]
    fn trees_that_do_not_hold_together_are_refused() {
        for nodes in [
            vec![],
            vec![node(1, "a", Some(1.0))],
            vec![node(0, "a", None)],
            vec![node(0, "a", Some(1.0)), node(1, "b", Some(1.0))],
            vec![node(0, "a", Some(-1.0))],
            vec![node(0, "a", Some(f64::NAN))],
            vec![node(0, "a", None), node(2, "b", Some(1.0))],
        ] {
            assert!(chart(nodes).to_xml("rId1").is_err());
        }
    }
}
