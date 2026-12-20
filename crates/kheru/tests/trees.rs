//! Sunbursts, treemaps and pareto charts, and new data for the kinds of
//! charts PowerPoint has since 2016.

mod common;
use common::{holds, sound, text};
use kheru::{Assets, Limits, Problem, render};
use kheru_ooxml::chartex::NS_CX;
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::Element;
use serde_json::{Value, json};

fn render_doc(doc: &Value, assets: &Assets) -> Result<(Vec<u8>, Vec<Problem>), Vec<Problem>> {
    match render(doc.to_string().as_bytes(), assets, &Limits::default()) {
        Ok(out) => Ok((out.pptx, out.warnings)),
        Err(f) => Err(f.problems),
    }
}

fn run(chart: &Value) -> Result<(Vec<u8>, Vec<Problem>), Vec<Problem>> {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "chart": chart}]});
    render_doc(&doc, &Assets::new())
}

fn done(chart: &Value) -> (Package, Vec<Problem>) {
    let (pptx, warnings) = run(chart).unwrap_or_else(|p| panic!("{p:?}"));
    (sound(&pptx), warnings)
}

fn world() -> Value {
    json!([
        {"name": "Asia", "children": [{"name": "India", "value": 8}, {"name": "Japan", "value": 16}]},
        {"name": "Europe", "children": [
            {"name": "Germany", "children": [{"name": "Berlin", "value": 12}, {"name": "Munich", "value": 9}]},
            {"name": "France", "value": 14}]},
        {"name": "Africa", "value": 7}])
}

fn part(pkg: &Package, name: &str) -> Element {
    pkg.xml(name, &kheru_ooxml::Limits::default()).unwrap()
}

/// The rows of the chart part: the names that lead to a value, and it.
fn rows(chart: &Element) -> Vec<(Vec<String>, String)> {
    let data = chart.path(NS_CX, &["chartData", "data"]).unwrap();
    let points = |level: &Element| -> Vec<(usize, String)> {
        level
            .elements()
            .map(|p| (p.attr("idx").unwrap().parse().unwrap(), p.text()))
            .collect()
    };
    let values = data.path(NS_CX, &["numDim", "lvl"]).unwrap();
    let mut out: Vec<(Vec<String>, String)> = points(values)
        .into_iter()
        .map(|(_, v)| (Vec::new(), v))
        .collect();
    let names = data.child(NS_CX, "strDim").unwrap();
    let levels: Vec<&Element> = names.children_named(NS_CX, "lvl").collect();
    for level in levels.into_iter().rev() {
        for (i, name) in points(level) {
            out[i].0.push(name);
        }
    }
    out
}

fn row(way: &[&str], value: &str) -> (Vec<String>, String) {
    (way.iter().map(|w| (*w).to_owned()).collect(), value.into())
}

#[test]
fn a_tree_is_a_chart_of_powerpoint_and_a_drawing_for_others() {
    for kind in ["sunburst", "treemap"] {
        let (pkg, warnings) = done(&json!({"kind": kind, "tree": world()}));
        assert!(
            warnings.iter().all(|w| w.message.contains("no room")),
            "{warnings:?}"
        );
        let chart = part(&pkg, "/ppt/charts/chartEx1.xml");
        // The largest stands first on every level.
        assert_eq!(
            rows(&chart),
            [
                row(&["Europe", "Germany", "Berlin"], "12"),
                row(&["Europe", "Germany", "Munich"], "9"),
                row(&["Europe", "France"], "14"),
                row(&["Asia", "Japan"], "16"),
                row(&["Asia", "India"], "8"),
                row(&["Africa"], "7"),
            ]
        );
        let slide = part(&pkg, "/ppt/slides/slide1.xml");
        let tree = slide.path(ns::P, &["cSld", "spTree"]).unwrap();
        let both = tree.child(ns::MC, "AlternateContent").unwrap();
        let choice = both.child(ns::MC, "Choice").unwrap();
        let other = both.child(ns::MC, "Fallback").unwrap();
        let id = |e: Option<&Element>| e.unwrap().attr("id").unwrap().to_owned();
        let frame = choice.child(ns::P, "graphicFrame").unwrap();
        let group = other.child(ns::P, "grpSp").unwrap();
        assert_eq!(
            id(frame.path(ns::P, &["nvGraphicFramePr", "cNvPr"])),
            id(group.path(ns::P, &["nvGrpSpPr", "cNvPr"]))
        );
        let all = group.text();
        for name in ["Berlin", "France", "Europe", "Africa"] {
            assert!(all.contains(name), "{kind}: {name}");
        }
    }
}

#[test]
fn data_that_make_no_tree_are_refused() {
    let one = |node: Value| json!({"kind": "sunburst", "tree": [node]});
    let mut deep = json!({"name": "x", "value": 1});
    for _ in 0..9 {
        deep = json!({"name": "x", "children": [deep]});
    }
    let many: Vec<Value> = (0..501)
        .map(|i| json!({"name": format!("n{i}"), "value": 1}))
        .collect();
    for (chart, words) in [
        (json!({"kind": "sunburst"}), "needs its parts"),
        (
            json!({"kind": "treemap", "series": [{"values": [1]}]}),
            "needs its parts",
        ),
        (json!({"kind": "pie", "tree": world()}), "not \"tree\""),
        (json!({"kind": "pie"}), "no series"),
        (one(json!({"name": "a"})), "neither"),
        (one(json!({"name": " ", "value": 1})), "no name"),
        (one(json!({"name": "a", "value": 0})), "above zero"),
        (one(json!({"name": "a", "value": -3})), "above zero"),
        (one(json!({"name": "a", "value": 1e308})), "above zero"),
        (
            one(json!({"name": "a", "value": 5, "children": [{"name": "b", "value": 4}]})),
            "add up to 4",
        ),
        (
            json!({"kind": "treemap", "tree": [{"name": "a", "value": 1}, {"name": "a", "value": 2}]}),
            "same name",
        ),
        (one(deep), "levels deep"),
        (json!({"kind": "treemap", "tree": many}), "up to 500 parts"),
        (
            json!({"kind": "treemap", "format": "0 \"t", "tree": world()}),
            "not a number format",
        ),
    ] {
        let problems = run(&chart).err().unwrap_or_else(|| panic!("{words}"));
        assert!(
            problems.iter().any(|p| p.message.contains(words)),
            "{words}: {problems:?}"
        );
    }
    // The sum may be said where it is right.
    let right = one(json!({"name": "a", "value": 4, "children": [{"name": "b", "value": 4}]}));
    assert!(run(&right).is_ok());
}

#[test]
fn labels_hold_what_is_asked_for() {
    let labels = |more: Value| {
        let mut chart = json!({"kind": "treemap", "tree": world()});
        for (k, v) in more.as_object().unwrap() {
            chart[k] = v.clone();
        }
        let (pkg, warnings) = done(&chart);
        (
            text(&pkg, "/ppt/charts/chartEx1.xml"),
            part(&pkg, "/ppt/slides/slide1.xml").text(),
            warnings,
        )
    };
    let (chart, _, _) = labels(json!({}));
    assert!(chart.contains("categoryName=\"1\" value=\"0\""));
    let (chart, slide, warnings) = labels(json!({"labels": true, "format": "#,##0 \"t\""}));
    assert!(chart.contains("categoryName=\"1\" value=\"1\"") && slide.contains("12 t"));
    assert!(chart.contains("formatCode=\"0 &quot;t&quot;\"") && warnings.is_empty());
    let (chart, _, warnings) = labels(json!({"labels": true, "format": "0.0"}));
    assert!(
        !chart.contains("cx:numFmt") && warnings.len() == 1,
        "{warnings:?}"
    );
    let (chart, slide, _) = labels(json!({"labels": false}));
    assert!(!chart.contains("cx:dataLabels") && !slide.contains("Berlin"));
}

#[test]
fn every_label_can_be_read_on_its_part() {
    for theme in ["kheru", "midnight", "paper"] {
        for kind in ["sunburst", "treemap"] {
            for highlight in [json!([]), json!("Germany")] {
                let doc = json!({"kheru": 1, "theme": theme, "slides": [{"title": "T",
                    "chart": {"kind": kind, "tree": world(), "highlight": highlight}}]});
                let Ok((_, warnings)) = render_doc(&doc, &Assets::new()) else {
                    continue;
                };
                assert!(
                    !warnings.iter().any(|w| w.message.contains("contrast")),
                    "{theme} {kind}: {warnings:?}"
                );
            }
        }
    }
}

#[test]
fn a_pareto_chart_sorts_and_adds_up() {
    let (pkg, warnings) = done(&json!({"kind": "pareto", "categories": ["a", "b", "c"],
        "series": [{"name": "N", "values": [20, 50, 30]}]}));
    assert!(warnings.is_empty(), "{warnings:?}");
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    let at = |t: &str| chart.find(t).unwrap_or_else(|| panic!("{t}"));
    assert!(at("<c:v>b</c:v>") < at("<c:v>c</c:v>") && at("<c:v>c</c:v>") < at("<c:v>a</c:v>"));
    assert!(chart.contains("<c:v>0.5</c:v>") && chart.contains("<c:v>0.8</c:v>"));
    // Taken away, PowerPoint would measure the bars by the other axis.
    assert!(chart.contains("<c:tickLblPos val=\"none\"/>"));
    for (series, words) in [
        (json!([{"values": [1, -1]}]), "not below zero"),
        (json!([{"values": [0, null]}]), "add up to nothing"),
        (json!([{"values": [1]}, {"values": [1]}]), "one series"),
    ] {
        let problems = run(&json!({"kind": "pareto", "series": series})).unwrap_err();
        assert!(problems[0].message.contains(words), "{problems:?}");
    }
}

/// Changes the chart "C" on the only slide of a file.
fn change(file: &[u8], data: &Value) -> Result<(Vec<u8>, Vec<Problem>), Vec<Problem>> {
    let mut files = Assets::new();
    files.insert("f.pptx".into(), file.to_vec());
    let doc = json!({"kheru": 1, "edit": "f.pptx",
                     "changes": [{"slide": 1, "charts": {"C": data}}]});
    render_doc(&doc, &files)
}

fn color_of(chart: &Element, at: usize) -> String {
    let region = chart.path(NS_CX, &["chart", "plotArea", "plotAreaRegion", "series"]);
    let point = region.unwrap().children_named(NS_CX, "dataPt").nth(at);
    let fill = point.unwrap().path(NS_CX, &["spPr"]).unwrap();
    fill.child(ns::A, "solidFill").unwrap().to_xml()
}

#[test]
fn a_tree_in_a_file_gets_new_data_and_keeps_its_colours() {
    let (file, _) = run(&json!({"kind": "treemap", "name": "C", "title": "Old",
        "labels": true, "alt": "old", "tree": world()}))
    .unwrap();
    let before = part(&sound(&file), "/ppt/charts/chartEx1.xml");
    let new = json!([
        {"name": "Asia", "children": [{"name": "Japan", "value": 50}, {"name": "China", "value": 30}]},
        {"name": "Oceania", "value": 20},
        {"name": "Europe", "value": 5}]);
    let data = json!({"tree": new, "title": "New", "alt": "new"});
    let (once, warnings) = change(&file, &data).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    // What was changed can be changed again.
    let (twice, _) = change(&once, &data).unwrap();
    for file in [once, twice] {
        let pkg = holds(&file).unwrap();
        let after = part(&pkg, "/ppt/charts/chartEx1.xml");
        assert_eq!(
            rows(&after),
            [
                row(&["Asia", "Japan"], "50"),
                row(&["Asia", "China"], "30"),
                row(&["Oceania"], "20"),
                row(&["Europe"], "5"),
            ]
        );
        // Japan: the part after its branch, before and after.
        assert_eq!(color_of(&before, 6), color_of(&after, 1));
        assert_eq!(color_of(&after, 1), color_of(&after, 2));
        let slide = text(&pkg, "/ppt/slides/slide1.xml");
        assert!(slide.contains("Oceania") && !slide.contains("Berlin"));
        assert!(!slide.contains("\"old\"") && after.to_xml().contains(">New<"));
        let books = pkg.names().filter(|n| n.ends_with(".xlsx")).count();
        assert_eq!(books, 1);
    }
    for (data, words) in [
        (json!({"series": [{"values": [1]}]}), "parts within parts"),
        (json!({"tree": []}), "needs its parts"),
        (json!({"tree": [{"name": "a"}]}), "neither"),
    ] {
        let problems = change(&file, &data).unwrap_err();
        assert!(problems[0].message.contains(words), "{problems:?}");
    }
    // Only the title: the numbers and their workbook stay.
    let (titled, _) = change(&file, &json!({"title": "Other"})).unwrap();
    let after = part(&sound(&titled), "/ppt/charts/chartEx1.xml");
    assert_eq!(rows(&after), rows(&before));
}

/// A file with a chart as PowerPoint makes it, of the given kind.
fn native(layout: &str, extra: &str, names: &[&str], values: &[f64]) -> Vec<u8> {
    let (file, _) = run(&json!({"kind": "treemap", "name": "C", "tree": world()})).unwrap();
    let mut pkg = sound(&file);
    let n = values.len();
    let points = |all: Vec<String>| -> String {
        all.iter()
            .enumerate()
            .map(|(i, v)| format!("<cx:pt idx=\"{i}\">{v}</cx:pt>"))
            .collect()
    };
    let cat = if names.is_empty() {
        String::new()
    } else {
        format!(
            "<cx:strDim type=\"cat\"><cx:f>Sheet1!$A$2:$A$9</cx:f><cx:lvl ptCount=\"{n}\">{}</cx:lvl></cx:strDim>",
            points(names.iter().map(|s| (*s).to_owned()).collect())
        )
    };
    let xml = format!(
        "<cx:chartSpace xmlns:cx=\"{NS_CX}\" xmlns:r=\"{}\"><cx:chartData><cx:externalData r:id=\"rId1\"/>\
         <cx:data id=\"3\">{cat}<cx:numDim type=\"val\"><cx:f>Sheet1!$B$2:$B$9</cx:f><cx:lvl ptCount=\"{n}\">{}</cx:lvl></cx:numDim></cx:data></cx:chartData>\
         <cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId=\"{layout}\"><cx:dataPt idx=\"0\"/><cx:dataPt idx=\"3\"/><cx:dataId val=\"3\"/>{extra}</cx:series>\
         <cx:series layoutId=\"{layout}\" hidden=\"1\"><cx:dataId val=\"3\"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>",
        ns::R,
        points(values.iter().map(ToString::to_string).collect())
    );
    pkg.put_xml("/ppt/charts/chartEx1.xml", kheru_ooxml::chartex::CT, xml)
        .unwrap();
    pkg.write().unwrap()
}

#[test]
fn charts_made_in_powerpoint_get_new_rows() {
    let totals = "<cx:layoutPr><cx:subtotals><cx:idx val=\"0\"/><cx:idx val=\"3\"/></cx:subtotals></cx:layoutPr>";
    let bins = "<cx:layoutPr><cx:binning/></cx:layoutPr>";
    let names = ["a", "b", "c", "d"];
    let three = json!({"categories": ["x", "y", "z"], "series": [{"values": [9, 4, 2]}]});
    for (layout, extra, names, data) in [
        ("waterfall", totals, &names[..], three.clone()),
        ("funnel", "", &names[..], three.clone()),
        ("boxWhisker", "", &names[..], three),
        (
            "clusteredColumn",
            bins,
            &[],
            json!({"series": [{"values": [1, 2, 2, 3, 9]}]}),
        ),
    ] {
        let file = native(layout, extra, names, &[10.0, 5.0, 3.0, 12.0]);
        let (pptx, _) = change(&file, &data).unwrap_or_else(|p| panic!("{layout}: {p:?}"));
        let pkg = holds(&pptx).unwrap();
        let xml = text(&pkg, "/ppt/charts/chartEx1.xml");
        assert!(
            !xml.contains("hidden=")
                && (xml.contains("<cx:dataPt idx=\"3\"") == (layout == "clusteredColumn")),
            "{xml}"
        );
        assert!(xml.contains(&format!("layoutId=\"{layout}\"")));
        if layout == "waterfall" {
            assert!(xml.contains("<cx:idx val=\"0\"/>") && !xml.contains("<cx:idx val=\"3\"/>"));
        }
        if layout == "clusteredColumn" {
            assert!(xml.contains("ptCount=\"5\"") && !xml.contains("strDim"));
        } else {
            assert!(xml.contains(">x</cx:pt>") && !xml.contains(">a</cx:pt>"));
        }
        // Programs that do not know the kind get one of Kheru's charts.
        let slide = part(&pkg, "/ppt/slides/slide1.xml");
        let mut older = 0;
        slide.walk(&mut |e| older += usize::from(e.is(ns::C, "chart")));
        assert_eq!(older, 1, "{layout}");
        let (again, _) = change(&pptx, &data).unwrap();
        let charts = holds(&again).unwrap();
        let charts = charts
            .names()
            .filter(|n| n.starts_with("/ppt/charts/chart"));
        assert_eq!(charts.count(), 2, "{layout}");
    }
    let funnel = native("funnel", "", &names, &[10.0, 5.0, 3.0, 12.0]);
    for (data, words) in [
        (json!({"categories": ["x"]}), "1 categories and 4 values"),
        (json!({"series": [{}, {}]}), "keeps that number"),
        (json!({"series": [{"values": []}]}), "no values"),
        (json!({"tree": world()}), "no sunburst"),
        (json!({"title": "T"}), "no title"),
    ] {
        let problems = change(&funnel, &data).unwrap_err();
        assert!(problems[0].message.contains(words), "{problems:?}");
    }
    let map = native("regionMap", "", &names, &[1.0; 4]);
    let problems = change(&map, &json!({"series": [{}]})).unwrap_err();
    assert!(problems[0].message.contains("web"), "{problems:?}");
}

#[test]
fn numbers_keep_their_format_when_the_data_change() {
    let names = ["a", "b", "c", "d"];
    let file = native("waterfall", "", &names, &[0.1, 0.5, 0.3, 0.2]);
    let mut pkg = sound(&file);
    let ex = "/ppt/charts/chartEx1.xml";
    let xml = text(&pkg, ex).replace(
        "<cx:numDim type=\"val\"><cx:f>Sheet1!$B$2:$B$9</cx:f><cx:lvl ",
        "<cx:numDim type=\"val\"><cx:f>Sheet1!$B$2:$B$9</cx:f><cx:lvl formatCode=\"0.0%\" ",
    );
    assert!(xml.contains("0.0%"));
    pkg.get_mut(ex).unwrap().data = xml.into_bytes();
    let data = json!({"categories": ["x", "y"], "series": [{"values": [0.6, 0.2]}]});
    let (after, _) = change(&pkg.write().unwrap(), &data).unwrap();
    let pkg = holds(&after).unwrap();
    assert!(text(&pkg, ex).contains("formatCode=\"0.0%\""));
    // Also in the workbook and in the chart for other programs.
    let older = pkg
        .names()
        .find(|n| n.starts_with("/ppt/charts/chart") && !n.contains("Ex"))
        .unwrap()
        .to_owned();
    assert!(text(&pkg, &older).contains("0.0%"));
    let book = pkg
        .names()
        .find(|n| n.ends_with(".xlsx"))
        .unwrap()
        .to_owned();
    let book = Package::read(
        &pkg.get(&book).unwrap().data,
        &kheru_ooxml::Limits::default(),
    )
    .unwrap();
    assert!(text(&book, "/xl/styles.xml").contains("0.0%"));

    let (file, _) = run(&json!({"kind": "treemap", "name": "C",
        "labels": {"value": true, "format": "0 \"t\""}, "tree": world()}))
    .unwrap();
    let (after, _) = change(&file, &json!({"tree": [{"name": "A", "value": 4}]})).unwrap();
    let xml = text(&holds(&after).unwrap(), ex);
    assert!(xml.contains("formatCode=\"0 &quot;t&quot;\""), "{xml}");
}

#[test]
fn a_tree_in_a_turned_group_stands_upright_everywhere() {
    // Every frame of the chart and of its drawing: the turn and the place.
    let frames = |turn: f64| {
        let group = json!({"type": "group", "x": 100, "y": 100, "rotate": turn, "elements": [
            {"type": "chart", "kind": "sunburst", "alt": "A", "x": 0, "y": 0, "width": 300, "height": 300, "tree": world()},
            {"type": "shape", "x": 320, "y": 0, "width": 100, "height": 50}]});
        let doc = json!({"kheru": 1, "slides": [{"title": "T", "elements": [group]}]});
        let (pptx, warnings) = render_doc(&doc, &Assets::new()).unwrap();
        let told = warnings
            .iter()
            .any(|w| w.message.contains("cannot turn charts"));
        assert_eq!(told, turn != 0.0, "{warnings:?}");
        let mut out = Vec::new();
        part(&sound(&pptx), "/ppt/slides/slide1.xml").walk(&mut |e| {
            if e.local() == "AlternateContent" {
                e.walk(&mut |e| {
                    let off = e.child(ns::A, "off").filter(|_| e.local() == "xfrm");
                    let number = |k: &str| off.and_then(|o| o.attr(k)?.parse::<i64>().ok());
                    if let (Some(x), Some(y)) = (number("x"), number("y")) {
                        out.push((e.attr("rot").map(str::to_owned), x, y));
                    }
                });
            }
        });
        out
    };
    let (flat, turned) = (frames(0.0), frames(30.0));
    assert!(flat.len() > 10 && flat.len() == turned.len());
    let way = (turned[0].1 - flat[0].1, turned[0].2 - flat[0].2);
    for (a, b) in flat.iter().zip(&turned) {
        assert_eq!(a.0, b.0);
        assert!((b.1 - a.1 - way.0).abs() < 3 && (b.2 - a.2 - way.1).abs() < 3);
    }
}
