//! New data for the charts and tables of a file, and copies of its slides.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::Element;
use serde_json::{Value, json};

const BASE: &str = r#"{"kheru": 1, "slides": [
    {"title": "{{r.name}}", "notes": "Say hello", "comments": ["A remark"],
     "chart": {"name": "Sales", "kind": "column", "title": "Old", "categories": ["Oct", "Nov"], "alt": "Old numbers",
               "series": [{"name": "A", "values": [1, 2]}, {"name": "B", "values": [3, 4]}]}},
    {"title": "Table", "table": {"name": "Costs", "look": "striped", "header": [["Item", "2025"]],
               "rows": [["a", "1"], ["b", "2"]], "footer": [["Sum", "3"]]}},
    {"title": "More", "content": [
       {"type": "chart", "name": "Dots", "kind": "scatter", "series": [{"name": "A", "x": [1, 2], "values": [3, 4]}]},
       {"type": "chart", "name": "Pie", "kind": "pie", "categories": ["x", "y", "z"], "series": [{"values": [1, 2, 3]}]}]},
    {"title": "Merged", "table": {"name": "M", "rows": [[{"type": "cell", "content": "both", "colspan": 2}], ["1", "2"]]}}
]}"#;

fn base() -> Vec<u8> {
    render(BASE.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn run(file: Vec<u8>, doc: &Value) -> Result<(Package, Vec<Problem>), Vec<Problem>> {
    let mut assets = Assets::new();
    assets.insert("file.pptx".into(), file);
    match render(doc.to_string().as_bytes(), &assets, &Limits::default()) {
        Ok(out) => Ok((sound(&out.pptx), out.warnings)),
        Err(f) => Err(f.problems),
    }
}

fn doc(changes: Value) -> Value {
    json!({"kheru": 1, "edit": "file.pptx", "changes": changes})
}

fn done(changes: Value) -> Package {
    run(base(), &doc(changes))
        .unwrap_or_else(|p| panic!("{p:?}"))
        .0
}

fn failed(changes: Value) -> String {
    let problems = run(base(), &doc(changes)).expect_err("it should fail");
    problems
        .iter()
        .map(|p| format!("{}: {}", p.path, p.message))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The slides in the order they are shown.
fn slides(pkg: &Package) -> Vec<String> {
    let pres = pkg
        .xml("/ppt/presentation.xml", &kheru_ooxml::Limits::default())
        .unwrap();
    pres.elements()
        .find(|e| e.local() == "sldIdLst")
        .unwrap()
        .elements()
        .map(|e| {
            let id = e.attr_ns(kheru_ooxml::ns::R, "id").unwrap();
            pkg.target("/ppt/presentation.xml", id).unwrap()
        })
        .collect()
}

fn charts(pkg: &Package, slide: &str) -> Vec<String> {
    pkg.targets_by_type(slide, kheru_ooxml::ns::rel::CHART)
}

fn chart(pkg: &Package, name: &str) -> Element {
    pkg.xml(name, &kheru_ooxml::Limits::default()).unwrap()
}

/// The values a chart shows: for every series the name and the points.
fn shown(root: &Element) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    root.walk(&mut |e| {
        if e.local() != "ser" {
            return;
        }
        let points = |name: &str| {
            let mut list = Vec::new();
            for part in e.elements().filter(|e| e.local() == name) {
                part.walk(&mut |p| {
                    if p.local() == "v" {
                        list.push(p.text());
                    }
                });
            }
            list
        };
        let mut values = points("val");
        values.extend(points("yVal"));
        out.push((points("tx").concat(), values));
    });
    out
}

/// The sheet of the workbook a chart carries.
fn sheet(pkg: &Package, chart: &str) -> String {
    let books = pkg.targets_by_type(chart, kheru_ooxml::ns::rel::PACKAGE);
    assert_eq!(books.len(), 1, "{books:?}");
    let book = Package::read(
        &pkg.get(&books[0]).unwrap().data,
        &kheru_ooxml::Limits::default(),
    )
    .unwrap();
    text(&book, "/xl/worksheets/sheet1.xml")
}

#[test]
fn a_chart_gets_new_data_and_keeps_its_look() {
    let pkg = done(json!([{"slide": 1, "charts": {"Sales": {
        "title": "New", "categories": ["Oct", "Nov", "Dec"], "alt": "New numbers",
        "series": [{"values": [5, null, 7]}, {"name": "C", "values": [1, 2, 3]}, {"name": "D", "values": [4, 5, 6]}]}}}]));
    let slide = &slides(&pkg)[0];
    let name = &charts(&pkg, slide)[0];
    let root = chart(&pkg, name);
    let strings = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        shown(&root),
        [
            ("A".to_owned(), strings(&["5", "7"])),
            ("C".to_owned(), strings(&["1", "2", "3"])),
            ("D".to_owned(), strings(&["4", "5", "6"])),
        ]
    );
    let xml = text(&pkg, name);
    assert!(xml.contains("<a:t>New</a:t>") && !xml.contains("<a:t>Old</a:t>"));
    // The new series is drawn in a colour of its own.
    for accent in ["accent1", "accent2", "accent3"] {
        assert!(xml.contains(accent), "{accent}");
    }
    // The workbook says the same as the chart.
    let sheet = sheet(&pkg, name);
    for word in ["Dec", ">D<", "<v>7</v>"] {
        assert!(sheet.contains(word), "{word}: {sheet}");
    }
    assert!(!sheet.contains(">B<"));
    assert!(text(&pkg, slide).contains("New numbers"));
    // The old workbook is gone.
    assert_eq!(pkg.names().filter(|n| n.ends_with(".xlsx")).count(), 3);
}

#[test]
fn what_a_change_of_a_chart_leaves_out_stays() {
    let pkg = done(json!([{"slide": 1, "charts": {"Sales": {"categories": ["1", "2"]}}}]));
    let name = &charts(&pkg, &slides(&pkg)[0])[0];
    let old: Vec<_> = shown(&chart(&pkg, name)).into_iter().map(|s| s.0).collect();
    assert_eq!(old, ["A", "B"]);
    let pkg = done(json!([{"slide": 3, "charts": {
        "Dots": {"series": [{"x": [1, 2, 3], "values": [4, 5, 6]}, {"name": "B", "x": [9], "values": [8]}]},
        "Pie": {"categories": ["x"], "series": [{"values": [1]}]}}}]));
    let all = charts(&pkg, &slides(&pkg)[2]);
    assert_eq!(all.len(), 2);
    for name in all {
        let root = chart(&pkg, &name);
        let mut points = 0;
        root.walk(&mut |e| points += usize::from(e.local() == "dPt"));
        // Colours of slices that are gone go as well.
        assert!(points <= 1, "{points}");
    }
}

#[test]
fn data_that_does_not_fit_a_chart_is_an_error() {
    let case =
        |name: &str, n: u32, data: Value| failed(json!([{"slide": n, "charts": {name: data}}]));
    let said = case("Sales", 1, json!({"series": [{"values": [1, 2, 3]}]}));
    assert!(
        said.contains("/series/0: the series has 3 values, but there are 2"),
        "{said}"
    );
    let said = case("Sales", 1, json!({"categories": ["a"]}));
    assert!(said.contains("there are 1 categories"), "{said}");
    let said = case("Sales", 1, json!({"series": [{"x": [1, 2]}]}));
    assert!(said.contains("has no \"x\""), "{said}");
    let said = case("Sales", 1, json!({"series": [{}, {}, {"name": "x"}]}));
    assert!(said.contains("needs \"values\""), "{said}");
    let said = case("Dots", 3, json!({"categories": ["a"]}));
    assert!(said.contains("no categories"), "{said}");
    let said = case("Dots", 3, json!({"series": [{"values": [1]}]}));
    assert!(said.contains("1 \"values\" but 2 \"x\""), "{said}");
    let said = case("Pie", 3, json!({"series": [{}, {"values": [1, 2, 3]}]}));
    assert!(said.contains("one series"), "{said}");
    let said = case("Costs", 2, json!({"title": "x"}));
    assert!(said.contains("not a chart"), "{said}");
    let said = case("Nothing", 1, json!({}));
    assert!(said.contains("Nothing"), "{said}");
}

/// The texts of the first table of a slide, row by row.
fn table(pkg: &Package, slide: usize) -> Vec<Vec<String>> {
    let xml = chart(pkg, &slides(pkg)[slide]);
    let mut rows = Vec::new();
    xml.walk(&mut |e| {
        if e.local() == "tr" {
            rows.push(
                e.elements()
                    .filter(|c| c.local() == "tc")
                    .map(|c| {
                        let mut t = String::new();
                        c.walk(&mut |e| {
                            if e.local() == "t" {
                                t.push_str(&e.text());
                            }
                        });
                        t
                    })
                    .collect(),
            );
        }
    });
    rows
}

#[test]
fn a_table_gets_new_rows_and_columns() {
    let pkg = done(json!([{"slide": 2, "tables": {"Costs": {
        "rows": [["x", 1], ["y", 2], ["z", 3], [null, 4]]}}}]));
    assert_eq!(
        table(&pkg, 1),
        [
            ["Item", "2025"],
            ["x", "1"],
            ["y", "2"],
            ["z", "3"],
            ["", "4"],
            ["Sum", "3"]
        ]
    );
    // The line above the total stays above the total, and nowhere else.
    let xml = text(&pkg, &slides(&pkg)[1]);
    let solid: Vec<bool> = xml
        .split("<a:tr ")
        .skip(1)
        .map(|r| {
            let line = r.split("<a:lnB").nth(1).unwrap_or_default();
            line.split("</a:lnB>").next().unwrap().contains("solidFill")
        })
        .collect();
    assert_eq!(solid, [false, false, false, false, true, false]);

    let pkg = done(json!([{"slide": 2, "tables": {"Costs": {
        "header": [["Item", "a", "b", "c"]], "rows": [["x", 1, 2, 3]], "footer": [["Sum", 1, 2, 3]]}}}]));
    assert_eq!(table(&pkg, 1).len(), 3);
    assert!(table(&pkg, 1).iter().all(|r| r.len() == 4));
    let old = text(
        &done(json!([{"slide": 2, "hidden": true}])),
        &slides(&pkg)[1],
    );
    let width = |xml: &str| -> i64 {
        xml.split("<a:gridCol w=\"")
            .skip(1)
            .map(|w| w.split('"').next().unwrap().parse::<i64>().unwrap())
            .sum()
    };
    let (a, b) = (width(&old), width(&text(&pkg, &slides(&pkg)[1])));
    assert!((a - b).abs() < 10, "{a} {b}");

    let pkg = done(json!([{"slide": 2, "tables": {"Costs": {
        "header": [["One"]], "rows": [["x"]], "footer": [["y"]]}}}]));
    assert_eq!(table(&pkg, 1), [["One"], ["x"], ["y"]]);
    let pkg = done(json!([{"slide": 4, "tables": {"M": {"rows": [["new", null], ["3", null]]}}}]));
    assert_eq!(table(&pkg, 3), [["new", ""], ["3", "2"]]);
}

#[test]
fn rows_that_do_not_fit_a_table_are_an_error() {
    let case =
        |name: &str, n: u32, data: Value| failed(json!([{"slide": n, "tables": {name: data}}]));
    let said = case("Costs", 2, json!({"rows": [["a", "b", "c"]]}));
    assert!(said.contains("has 2 columns and gets 3"), "{said}");
    let said = case("Costs", 2, json!({"rows": [["a", "b"], ["c"]]}));
    assert!(said.contains("/rows/1: the row has 1 cells"), "{said}");
    let said = case(
        "Costs",
        2,
        json!({"header": [["a", "b"], ["a", "b"], ["a", "b"], ["a", "b"]]}),
    );
    assert!(said.contains("fewer than"), "{said}");
    let said = case("M", 4, json!({"rows": [["a", "b"]]}));
    assert!(said.contains("merged cells"), "{said}");
    let said = case("M", 4, json!({"rows": [["a", "b"], ["c", "d"]]}));
    assert!(said.contains("/rows/0/1: the cell lies below"), "{said}");
    let said = case("Sales", 1, json!({"rows": [["a"]]}));
    assert!(said.contains("not a table"), "{said}");
}

#[test]
fn a_slide_is_copied_for_every_entry() {
    let mut doc = doc(json!([
        {"type": "each", "in": "regions", "as": "r", "content": [
            {"slide": 1, "copy": true, "fill": true, "with": {"r": "{{r}}"},
             "charts": {"Sales": {"series": [{"values": "{{r.sales}}"}], "alt": "Sales of {{r.name}}"}}}]},
        {"slide": 1, "remove": true}]));
    doc["data"] = json!({"regions": [
        {"name": "North", "sales": [10, 11]}, {"name": "South {{x}}", "sales": [20, 21]}]});
    let (pkg, warnings) = run(base(), &doc).unwrap();
    assert_eq!(warnings, Vec::new());
    let all = slides(&pkg);
    assert_eq!(all.len(), 5);
    let mut seen = Vec::new();
    for (slide, name, first) in [(&all[0], "North", "10"), (&all[1], "South {{x}}", "20")] {
        assert!(text(&pkg, slide).contains(name));
        let chart_part = charts(&pkg, slide).remove(0);
        assert_eq!(shown(&chart(&pkg, &chart_part))[0].1[0], first);
        assert!(sheet(&pkg, &chart_part).contains(&format!("<v>{first}</v>")));
        // Notes are copied and know their slide; comments are not copied.
        let notes = pkg.targets_by_type(slide, kheru_ooxml::ns::rel::NOTES_SLIDE);
        assert_eq!(
            pkg.targets_by_type(&notes[0], kheru_ooxml::ns::rel::SLIDE),
            [(*slide).clone()]
        );
        assert!(
            pkg.targets_by_type(slide, kheru_ooxml::ns::rel::COMMENTS)
                .is_empty()
        );
        seen.push(chart_part);
    }
    assert_ne!(seen[0], seen[1]);
    // Nothing of the slide that is gone is left.
    assert_eq!(charts(&pkg, &all[0]).len(), 1);
    assert_eq!(
        pkg.names().filter(|n| n.contains("/charts/chart")).count(),
        4
    );
}

#[test]
fn copies_stand_where_they_are_told_and_leave_the_slide_alone() {
    let pkg = done(json!([
        {"slide": 2, "copy": true, "title": "First", "after": 0},
        {"slide": 2, "copy": true, "title": "Behind"},
        {"replace": {"Table": "Everywhere"}}]));
    let titles: Vec<String> = slides(&pkg)
        .iter()
        .map(|s| {
            let xml = text(&pkg, s);
            ["First", "Behind", "Everywhere", "r.name", "More", "Merged"]
                .into_iter()
                .find(|t| xml.contains(&format!("{t}<")) || xml.contains(&format!("{t}}}")))
                .unwrap_or("?")
                .to_owned()
        })
        .collect();
    assert_eq!(
        titles,
        ["First", "r.name", "Everywhere", "Behind", "More", "Merged"]
    );
    let said = failed(json!([{"slide": 1, "copy": true, "remove": true}]));
    assert!(said.contains("makes a new slide"), "{said}");
    let said = failed(json!([{"copy": true}]));
    assert!(said.contains("which slide"), "{said}");
    let said = failed(json!([{"slide": 1, "with": {"a": 1}}]));
    assert!(said.contains("/with"), "{said}");
    let many: Vec<Value> = (0..600)
        .map(|_| json!({"slide": 1, "copy": true}))
        .collect();
    let said = failed(Value::Array(many));
    assert!(said.contains("500 is the most"), "{said}");
}

#[test]
fn an_object_of_the_data_goes_nowhere_but_into_with() {
    let mut doc = doc(json!([{"slide": 1, "title": "{{r}}"}]));
    doc["data"] = json!({"r": {"text": "x", "type": "shape"}});
    let problems = run(base(), &doc).unwrap_err();
    assert!(
        problems[0].message.contains("object of the data"),
        "{problems:?}"
    );
}

#[test]
fn what_another_slide_shows_does_not_change_with_a_chart() {
    // Two slides that show one chart.
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let all = slides(&pkg);
    let one = charts(&pkg, &all[0]).remove(0);
    let slide = pkg.get(&all[0]).unwrap().data.clone();
    let rels = pkg.rels(&all[0]).unwrap().clone();
    pkg.get_mut(&all[1]).unwrap().data = slide;
    let mut rels = rels;
    rels.retain(|r| {
        r.rel_type != kheru_ooxml::ns::rel::NOTES_SLIDE && !r.rel_type.ends_with("comments")
    });
    *pkg.rels_mut(&all[1]) = rels;
    let (pkg, _) = run(
        pkg.write().unwrap(),
        &doc(json!([{"slide": 1, "charts": {"Sales": {"series": [{"values": [8, 9]}], "alt": "x"}}}])),
    )
    .unwrap();
    let all = slides(&pkg);
    let (first, second) = (
        charts(&pkg, &all[0]).remove(0),
        charts(&pkg, &all[1]).remove(0),
    );
    assert_eq!(second, one);
    assert_ne!(first, second);
    assert_eq!(shown(&chart(&pkg, &second)).len(), 2);
    assert_eq!(shown(&chart(&pkg, &first)).len(), 1);
    assert!(sheet(&pkg, &second).contains(">B<"));
}

#[test]
fn days_on_an_axis_stay_days() {
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let name = charts(&pkg, &slides(&pkg)[0]).remove(0);
    let xml = text(&pkg, &name)
        .replace("c:catAx", "c:dateAx")
        .replace("<c:v>Oct</c:v>", "<c:v>46000</c:v>")
        .replace("<c:v>Nov</c:v>", "<c:v>46001</c:v>");
    let cat = xml.find("<c:cat>").unwrap();
    let mut xml = xml;
    while let Some(i) = xml[cat..].find("<c:cat><c:strRef>") {
        let start = cat + i;
        let end = start + xml[start..].find("</c:cat>").unwrap();
        let new = xml[start..end]
            .replace("strRef", "numRef")
            .replace("strCache", "numCache")
            .replace("<c:ptCount", "<c:formatCode>d mmm</c:formatCode><c:ptCount");
        xml.replace_range(start..end, &new);
    }
    pkg.get_mut(&name).unwrap().data = xml.into_bytes();
    let file = pkg.write().unwrap();
    let change = |cats: Value| {
        doc(
            json!([{"slide": 1, "charts": {"Sales": {"alt": "x", "categories": cats,
            "series": [{"values": [1, 2]}]}}}]),
        )
    };
    let (pkg, _) = run(file.clone(), &change(json!(["2026-12-18", "2026-12-19"]))).unwrap();
    let name = charts(&pkg, &slides(&pkg)[0]).remove(0);
    let xml = text(&pkg, &name);
    assert!(
        xml.contains("<c:v>46374</c:v>") && xml.contains("d mmm"),
        "{xml}"
    );
    assert!(sheet(&pkg, &name).contains("s=\"1\""));
    let problems = run(file, &change(json!(["2026-12-18", "Friday"]))).unwrap_err();
    assert!(problems[0].path.ends_with("/categories/1"), "{problems:?}");
}

#[test]
fn what_is_done_on_every_slide_is_done_on_copies() {
    let mut doc = doc(json!([
        {"slide": 1, "copy": true, "with": {"r": "{{a}}"}, "fill": true},
        {"fill": true},
        {"replace": {"Say": "Never"}, "slide": 1},
        {"replace": {"North": "N"}}]));
    doc["data"] = json!({"a": {"name": "North {{r.name}}"}, "r": {"name": "All"}});
    let (pkg, _) = run(base(), &doc).unwrap();
    let all = slides(&pkg);
    assert!(text(&pkg, &all[0]).contains("All"));
    // The value is not read as a placeholder by the second "fill".
    assert!(text(&pkg, &all[1]).contains("N {{r.name}}"));
}
