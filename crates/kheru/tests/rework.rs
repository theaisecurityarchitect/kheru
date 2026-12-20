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
        problems[0].message.contains("bring elements"),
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

/// The base file with one of its parts changed by hand.
fn patched(part: &str, patch: &dyn Fn(String) -> String) -> Vec<u8> {
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let kind = pkg.get(part).unwrap().content_type.clone();
    let old = text(&pkg, part);
    let new = patch(old.clone());
    assert_ne!(old, new, "nothing was changed");
    pkg.put_xml(part, &kind, new).unwrap();
    pkg.write().unwrap()
}

/// Changes a chart of a file and returns the chart, the package and what
/// was said about it.
fn rework(file: Vec<u8>, slide: usize, name: &str, data: Value) -> (String, Package, String) {
    let (pkg, said) = run(
        file,
        &doc(json!([{"slide": slide, "charts": {name: data}}])),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    let part = charts(&pkg, &slides(&pkg)[slide - 1])[0].clone();
    let said: Vec<String> = said.into_iter().map(|p| p.message).collect();
    (text(&pkg, &part), pkg, said.join("\n"))
}

fn sales() -> String {
    let pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    charts(&pkg, &slides(&pkg)[0])[0].clone()
}

#[test]
fn a_chart_with_a_new_title_keeps_its_workbook() {
    let before = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let part = sales();
    let book = |pkg: &Package| {
        let books = pkg.targets_by_type(&part, kheru_ooxml::ns::rel::PACKAGE);
        pkg.get(&books[0]).unwrap().data.clone()
    };
    let (xml, after, _) = rework(base(), 1, "Sales", json!({"title": "New"}));
    assert!(xml.contains("<a:t>New</a:t>"));
    assert_eq!(book(&before), book(&after));
}

#[test]
fn empty_lists_are_an_error() {
    let case = |data: Value| failed(json!([{"slide": 1, "charts": {"Sales": data}}]));
    let said = case(json!({"series": []}));
    assert!(said.contains("/series: the list is empty"), "{said}");
    let said = case(json!({"categories": []}));
    assert!(said.contains("/categories: "), "{said}");
}

#[test]
fn values_the_file_does_not_hold_are_asked_for() {
    // The names of the categories are gone, only the reference is left.
    let file = || {
        patched(&sales(), &|xml| {
            let mut out = String::new();
            let mut rest = xml.as_str();
            while let Some(at) = rest.find("<c:cat>") {
                let end = at + rest[at..].find("</c:cat>").unwrap();
                out.push_str(&rest[..at]);
                out.push_str("<c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f></c:strRef>");
                rest = &rest[end..];
            }
            out + rest
        })
    };
    let change = |data: Value| json!([{"slide": 1, "charts": {"Sales": data}}]);
    let some = json!({"series": [{"values": [1, 2]}, {}]});
    let problems = run(file(), &doc(change(some))).expect_err("it should fail");
    assert!(
        problems[0].message.contains("what the categories are"),
        "{problems:?}"
    );
    let all = json!({"categories": ["p", "q"], "series": [{"values": [1, 2]}, {}]});
    assert!(run(file(), &doc(change(all))).is_ok());
}

#[test]
fn an_axis_that_starts_at_zero_makes_room_for_losses() {
    let file = || {
        patched(&sales(), &|xml| {
            let at = xml.find("<c:valAx>").unwrap();
            let end = at + xml[at..].find("</c:scaling>").unwrap();
            let start = at + xml[at..].find("<c:scaling>").unwrap();
            format!(
                "{}<c:scaling><c:orientation val=\"minMax\"/><c:max val=\"50\"/><c:min val=\"0\"/>{}",
                &xml[..start],
                &xml[end..]
            )
        })
    };
    let data = |v: Value| json!({"series": [{"values": v}, {}]});
    let (xml, _, said) = rework(file(), 1, "Sales", data(json!([-5, 2])));
    assert!(
        !xml.contains("<c:min ") && xml.contains("<c:max val=\"50\"/>"),
        "{xml}"
    );
    assert!(!said.contains("cuts off"), "{said}");
    let (xml, _, said) = rework(file(), 1, "Sales", data(json!([5, 70])));
    assert!(xml.contains("<c:min val=\"0\"/>"));
    assert!(said.contains("set from 0 to 50 and cuts off"), "{said}");
}

#[test]
fn series_are_counted_as_the_legend_shows_them() {
    let file = patched(&sales(), &|xml| {
        xml.replace("<c:order val=\"0\"/>", "<c:order val=\"9\"/>")
    });
    // "B" is the first one now.
    let data = json!({"series": [{"values": [7, 8]}, {"values": [9, 10]}]});
    let (xml, pkg, _) = rework(file, 1, "Sales", data);
    assert!(xml.contains("val=\"9\""));
    let root = chart(&pkg, &sales());
    let strings = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        shown(&root),
        [
            ("A".to_owned(), strings(&["9", "10"])),
            ("B".to_owned(), strings(&["7", "8"])),
        ]
    );
}

#[test]
fn numbers_of_the_workbook_look_like_those_of_the_chart() {
    let file = patched(&sales(), &|xml| {
        xml.replace(
            "<c:formatCode>General</c:formatCode>",
            "<c:formatCode>0.0%</c:formatCode>",
        )
    });
    let data = json!({"series": [{"values": [0.5, 0.25]}, {}]});
    let (_, pkg, _) = rework(file, 1, "Sales", data);
    let books = pkg.targets_by_type(&sales(), kheru_ooxml::ns::rel::PACKAGE);
    let book = Package::read(
        &pkg.get(&books[0]).unwrap().data,
        &kheru_ooxml::Limits::default(),
    )
    .unwrap();
    let styles = text(&book, "/xl/styles.xml");
    assert!(styles.contains("formatCode=\"0.0%\""), "{styles}");
    assert!(text(&book, "/xl/worksheets/sheet1.xml").contains("r=\"B2\" s=\"2\""));
}

#[test]
fn two_frames_with_one_chart_go_apart() {
    let part = slides(&Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap())[0].clone();
    let file = patched(&part, &|xml| {
        let at = xml.find("<p:graphicFrame>").unwrap();
        let end = xml.find("</p:graphicFrame>").unwrap() + "</p:graphicFrame>".len();
        let twin = xml[at..end].replace("Sales", "Twin");
        format!("{}{twin}{}", &xml[..end], &xml[end..])
    });
    let data = json!({"series": [{"values": [70, 80]}, {}]});
    let (pkg, _) = run(file, &doc(json!([{"slide": 1, "charts": {"Twin": data}}]))).unwrap();
    let slide = slides(&pkg)[0].clone();
    let parts = charts(&pkg, &slide);
    assert_eq!(parts.len(), 2);
    let first = |part: &String| shown(&chart(&pkg, part))[0].1.clone();
    let mut all: Vec<_> = parts.iter().map(first).collect();
    all.sort();
    assert_eq!(all, [vec!["1", "2"], vec!["70", "80"]]);
    for part in &parts {
        sheet(&pkg, part);
    }
}

#[test]
fn the_copy_of_a_slide_does_not_name_comments_it_has_not() {
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let slide = slides(&pkg)[1].clone();
    let kind = pkg.get(&slide).unwrap().content_type.clone();
    pkg.put_xml(
        "/ppt/comments/modernComment_1.xml",
        "application/vnd.ms-powerpoint.comments+xml",
        "<p188:cmLst xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\"/>"
            .into(),
    )
    .unwrap();
    let rel = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
    let id = pkg.relate(&slide, rel, "/ppt/comments/modernComment_1.xml");
    let xml = text(&pkg, &slide).replace(
        "</p:sld>",
        &format!(
            "<p:extLst><p:ext uri=\"{{6950BFC3-D8DA-4A85-94F7-54DA5524770B}}\"><p188:commentRel xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\" r:id=\"{id}\"/></p:ext></p:extLst></p:sld>"
        ),
    );
    pkg.put_xml(&slide, &kind, xml).unwrap();
    let (pkg, _) = run(
        pkg.write().unwrap(),
        &doc(json!([{"slide": 2, "copy": true}])),
    )
    .unwrap();
    let all = slides(&pkg);
    assert!(text(&pkg, &all[1]).contains("commentRel"));
    let copy = text(&pkg, &all[2]);
    assert!(
        !copy.contains("commentRel") && !copy.contains("extLst"),
        "{copy}"
    );
}

#[test]
fn cells_of_new_columns_are_empty_unless_they_are_given() {
    let pkg = done(json!([{"slide": 2, "tables": {"Costs": {
        "header": [["Item", "2025", null]], "rows": [["a", "1", "2"]], "footer": [["Sum", null, null]]}}}]));
    assert_eq!(
        table(&pkg, 1),
        [["Item", "2025", ""], ["a", "1", "2"], ["Sum", "3", ""]]
    );
}

#[test]
fn slices_that_are_new_have_colours_of_their_own() {
    let pkg = done(
        json!([{"slide": 3, "charts": {"Pie": {"categories": ["a", "b", "c", "d", "e"],
        "series": [{"values": [1, 2, 3, 4, 5]}]}}}]),
    );
    let slide = slides(&pkg)[2].clone();
    let xml = charts(&pkg, &slide)
        .iter()
        .map(|c| text(&pkg, c))
        .find(|x| x.contains("pieChart"))
        .unwrap();
    assert_eq!(xml.matches("<c:dPt>").count(), 5);
    assert!(xml.contains("accent4") && xml.contains("accent5"), "{xml}");
}

#[test]
fn a_table_with_one_row_grows_without_lines_it_had_not() {
    let base = r#"{"kheru": 1, "slides": [{"title": "T", "table": {"name": "T",
        "header": [["a"]], "rows": [["b"]], "footer": [["c"]]}}]}"#;
    let file = render(base.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap()
        .pptx;
    let change = json!([{"slide": 1, "tables": {"T": {"rows": [["1"], ["2"], ["3"]]}}}]);
    let (pkg, _) = run(file, &doc(change)).unwrap();
    let xml = chart(&pkg, &slides(&pkg)[0]);
    let mut lines = Vec::new();
    xml.walk(&mut |e| {
        if e.local() == "lnB" {
            lines.push(e.attr("w").is_some());
        }
    });
    // Below the header and above the total, and nowhere else.
    assert_eq!(lines, [true, false, false, true, false]);
}

/// The base file with a small diagram (SmartArt) on its second slide, as
/// PowerPoint keeps one: what it says, how it is laid out, and the drawing.
fn with_diagram() -> Vec<u8> {
    const MS: &str = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";
    let rel = |n: &str| {
        format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{n}")
    };
    let names = r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;
    let text_of = |t: &str| {
        format!(
            "<a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{t}</a:t></a:r></a:p>"
        )
    };
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let slide = slides(&pkg)[1].clone();
    let drawing = pkg.relate(&slide, MS, "/ppt/diagrams/drawing1.xml");
    let data = format!(
        r#"<dgm:dataModel {names}><dgm:ptLst><dgm:pt modelId="{{00000000-0000-0000-0000-000000000001}}" type="doc"><dgm:prSet loTypeId="urn:microsoft.com/office/officeart/2005/8/layout/default" loCatId="list" qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1" qsCatId="simple" csTypeId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2" csCatId="accent1"/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{{00000000-0000-0000-0000-000000000002}}"><dgm:prSet/><dgm:spPr/><dgm:t>{}</dgm:t></dgm:pt><dgm:pt modelId="{{00000000-0000-0000-0000-000000000003}}"><dgm:prSet/><dgm:spPr/><dgm:t>{}</dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="{{00000000-0000-0000-0000-000000000004}}" srcId="{{00000000-0000-0000-0000-000000000001}}" destId="{{00000000-0000-0000-0000-000000000002}}" srcOrd="0" destOrd="0"/><dgm:cxn modelId="{{00000000-0000-0000-0000-000000000005}}" srcId="{{00000000-0000-0000-0000-000000000001}}" destId="{{00000000-0000-0000-0000-000000000003}}" srcOrd="1" destOrd="0"/></dgm:cxnLst><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="{drawing}" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#,
        text_of("Plan for {{r.name}}"),
        text_of("Build")
    );
    let shape = |x: u32, id: u32, t: &str| {
        format!(
            r#"<dsp:sp modelId="{{00000000-0000-0000-0000-00000000001{id}}}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="{x}" y="0"/><a:ext cx="1800000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></dsp:spPr><dsp:style><a:lnRef idx="2"><a:schemeClr val="lt1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style><dsp:txBody>{}</dsp:txBody><dsp:txXfrm><a:off x="{x}" y="0"/><a:ext cx="1800000" cy="900000"/></dsp:txXfrm></dsp:sp>"#,
            text_of(t)
        )
    };
    let drawn = format!(
        r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" {names}><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}{}</dsp:spTree></dsp:drawing>"#,
        shape(0, 1, "Plan for {{r.name}}"),
        shape(2_000_000, 2, "Build")
    );
    let uri = "urn:microsoft.com/office/officeart/2005/8";
    let layout = format!(
        r#"<dgm:layoutDef {names} uniqueId="{uri}/layout/default"><dgm:title val=""/><dgm:desc val=""/><dgm:catLst><dgm:cat type="list" pri="400"/></dgm:catLst><dgm:layoutNode name="diagram"><dgm:varLst><dgm:dir/><dgm:resizeHandles val="exact"/></dgm:varLst><dgm:alg type="snake"/><dgm:shape><dgm:adjLst/></dgm:shape><dgm:presOf/><dgm:constrLst/><dgm:ruleLst/><dgm:forEach name="Name0" axis="ch" ptType="node"><dgm:layoutNode name="node"><dgm:varLst><dgm:bulletEnabled val="1"/></dgm:varLst><dgm:alg type="tx"/><dgm:shape type="rect"><dgm:adjLst/></dgm:shape><dgm:presOf axis="desOrSelf" ptType="node"/><dgm:constrLst/><dgm:ruleLst/></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
    );
    let style = format!(
        r#"<dgm:styleDef {names} uniqueId="{uri}/quickstyle/simple1"><dgm:title val=""/><dgm:desc val=""/><dgm:catLst><dgm:cat type="simple" pri="10100"/></dgm:catLst></dgm:styleDef>"#
    );
    let colors = format!(
        r#"<dgm:colorsDef {names} uniqueId="{uri}/colors/accent1_2"><dgm:title val=""/><dgm:desc val=""/><dgm:catLst><dgm:cat type="accent1" pri="11200"/></dgm:catLst></dgm:colorsDef>"#
    );
    let mut ids = Vec::new();
    for (name, kind, xml) in [
        ("Data", "diagramData", data),
        ("Layout", "diagramLayout", layout),
        ("QuickStyle", "diagramStyle", style),
        ("Colors", "diagramColors", colors),
    ] {
        let part = format!("/ppt/diagrams/{}1.xml", name.to_lowercase());
        let ct = format!("application/vnd.openxmlformats-officedocument.drawingml.{kind}+xml");
        pkg.put_xml(&part, &ct, xml).unwrap();
        ids.push(pkg.relate(&slide, &rel(&format!("diagram{name}")), &part));
    }
    let ct = "application/vnd.ms-office.drawingml.diagramDrawing+xml";
    pkg.put_xml("/ppt/diagrams/drawing1.xml", ct, drawn)
        .unwrap();
    let frame = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="99" name="Steps" descr="Two steps"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1500000" y="5000000"/><a:ext cx="4000000" cy="900000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="{}" r:lo="{}" r:qs="{}" r:cs="{}"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree>"#,
        ids[0], ids[1], ids[2], ids[3]
    );
    let kind = pkg.get(&slide).unwrap().content_type.clone();
    let xml = text(&pkg, &slide).replace("</p:spTree>", &frame);
    pkg.put_xml(&slide, &kind, xml).unwrap();
    pkg.write().unwrap()
}

#[test]
fn the_text_of_diagrams_is_replaced_and_filled() {
    let change = json!({"kheru": 1, "edit": "file.pptx",
    "data": {"r": {"name": "Berlin"}},
    "changes": [
        {"slide": 2, "copy": true, "fill": true, "replace": {"Build": "Bauen"}},
        {"slide": 2, "replace": {"Build": "Ship"}}
    ]});
    let (pkg, said) = run(with_diagram(), &change).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(said.is_empty(), "{said:?}");
    let all = slides(&pkg);
    let parts = |slide: &str| {
        ["Data", "Drawing"].map(|n| {
            let rels = pkg.rels(slide).unwrap();
            let rel = rels
                .iter()
                .find(|r| r.rel_type.ends_with(&format!("diagram{n}")))
                .unwrap();
            text(&pkg, &pkg.target(slide, &rel.id).unwrap())
        })
    };
    for xml in parts(&all[1]) {
        assert!(xml.contains("Plan for {{r.name}}") && xml.contains(">Ship<"));
    }
    for xml in parts(&all[2]) {
        assert!(xml.contains("Plan for Berlin") && xml.contains(">Bauen<"));
    }
    // The drawing of it is drawn, not a grey box.
    let drawn = kheru_view::draw(
        &pkg.write().unwrap(),
        &kheru_view::Options::default(),
        &kheru_view::Limits::default(),
    )
    .unwrap();
    let notes: Vec<&String> = drawn.iter().flat_map(|p| &p.notes).collect();
    assert!(notes.is_empty(), "{notes:?}");
    if let Ok(dir) = std::env::var("KHERU_KEEP") {
        std::fs::write(format!("{dir}/art.pptx"), pkg.write().unwrap()).unwrap();
    }
}

#[test]
fn slides_that_stay_appear_in_another_way() {
    let base = r#"{"kheru": 1, "transition": "push", "slides": [
        {"title": "A", "bullets": ["x", "y"], "build": "fade"}, {"title": "B"}, {"title": "C"}]}"#;
    let file = render(base.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap()
        .pptx;
    let change = json!([{"transition": {"kind": "morph", "duration": 2}},
        {"slide": 1, "still": true}, {"slide": 2, "transition": "none"}]);
    let (pkg, _) = run(file.clone(), &doc(change)).unwrap_or_else(|p| panic!("{p:?}"));
    let all: Vec<String> = slides(&pkg).iter().map(|s| text(&pkg, s)).collect();
    assert!(all[0].contains("morph") && !all[0].contains("p:push"));
    assert!(!all[0].contains("p:timing"));
    assert!(!all[1].contains("transition"), "{}", all[1]);
    assert!(all[2].contains("morph") && all[2].contains("2000"));
    let wrong = json!([{"transition": {"kind": "gallery", "from": "top"}}]);
    let problems = run(file, &doc(wrong)).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].path, "/changes/0/transition/from");
}

#[test]
fn a_diagram_two_slides_show_changes_on_one_of_them() {
    let mut pkg = Package::read(&with_diagram(), &kheru_ooxml::Limits::default()).unwrap();
    let all = slides(&pkg);
    let theirs: Vec<(String, String, String)> = pkg
        .rels(&all[1])
        .unwrap()
        .iter()
        .filter(|r| r.rel_type.contains("/diagram"))
        .map(|r| {
            let target = pkg.target(&all[1], &r.id).unwrap();
            (r.id.clone(), r.rel_type.clone(), target)
        })
        .collect();
    // The third slide shows the very same parts.
    let xml = text(&pkg, &all[1]);
    let at = xml.rfind("<p:graphicFrame>").unwrap();
    let mut frame = xml[at..].split("</p:spTree>").next().unwrap().to_owned();
    for (id, rel, target) in &theirs {
        let new = pkg.relate(&all[2], rel, target);
        frame = frame.replace(&format!("=\"{id}\""), &format!("=\"@{new}\""));
    }
    let kind = pkg.get(&all[2]).unwrap().content_type.clone();
    let xml = text(&pkg, &all[2]).replace(
        "</p:spTree>",
        &format!("{}</p:spTree>", frame.replace("=\"@", "=\"")),
    );
    pkg.put_xml(&all[2], &kind, xml).unwrap();
    let file = pkg.write().unwrap();
    let words = |pkg: &Package, slide: &str| -> String {
        ["Data", "Drawing"]
            .iter()
            .flat_map(|n| {
                let rels = pkg.rels(slide).unwrap();
                rels.iter()
                    .filter(|r| r.rel_type.ends_with(&format!("diagram{n}")))
                    .map(|r| text(pkg, &pkg.target(slide, &r.id).unwrap()))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let change = doc(json!([{"slide": 2, "replace": {"Build": "Ship"}}]));
    let (done, _) = run(file.clone(), &change).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(words(&done, &all[1]).contains(">Ship<") && !words(&done, &all[1]).contains(">Build<"));
    assert!(words(&done, &all[2]).contains(">Build<") && !words(&done, &all[2]).contains(">Ship<"));
    // What the data puts into one is no placeholder for the other.
    let change = json!({"kheru": 1, "edit": "file.pptx",
        "data": {"r": {"name": "{{secret}}"}, "secret": "SECRET"}, "changes": [{"fill": true}]});
    let (done, _) = run(file, &change).unwrap_or_else(|p| panic!("{p:?}"));
    for slide in &all[1..3] {
        let words = words(&done, slide);
        assert!(words.contains("{{secret}}") && !words.contains("SECRET"));
    }
}

#[test]
fn a_slide_that_is_called_a_diagram_is_none() {
    let mut pkg = Package::read(&base(), &kheru_ooxml::Limits::default()).unwrap();
    let all = slides(&pkg);
    let kind = pkg.get(&all[1]).unwrap().content_type.clone();
    let xml = text(&pkg, &all[1]);
    let at = xml.find("<a:t>").unwrap() + "<a:t>".len();
    let xml = format!("{}{{{{r.name}}}} Build {}", &xml[..at], &xml[at..]);
    pkg.put_xml(&all[1], &kind, xml).unwrap();
    pkg.relate(
        &all[0],
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData",
        &all[1],
    );
    let file = pkg.write().unwrap();
    let change = doc(json!([{"slide": 1, "replace": {"Build": "Ship"}}]));
    if let Ok((done, _)) = run(file.clone(), &change) {
        assert!(text(&done, &all[1]).contains(" Build "));
    }
    let change = json!({"kheru": 1, "edit": "file.pptx",
        "data": {"r": {"name": "{{secret}}"}, "secret": "SECRET"}, "changes": [{"fill": true}]});
    let (done, _) = run(file, &change).unwrap_or_else(|p| panic!("{p:?}"));
    let xml = text(&done, &all[1]);
    assert!(xml.contains("{{secret}}") && !xml.contains("SECRET"));
}

#[test]
fn the_counted_columns_of_a_histogram_are_not_taken_for_data() {
    let file = |kind: &str| {
        render(
            json!({"kheru": 1, "slides": [{"title": "T", "chart": {"name": "H", "kind": kind, "alt": "x",
                "categories": (if kind == "column" { json!(["a", "b", "c"]) } else { json!([]) }),
                "series": [{"values": [1, 2, 9]}]}}]})
            .to_string()
            .as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
    };
    for (data, at) in [
        (json!({"series": [{"values": [10, 20, 30]}]}), "series"),
        (json!({"categories": ["a", "b", "c"]}), "categories"),
    ] {
        let changes = json!([{"slide": 1, "charts": {"H": data}}]);
        let problems = run(file("histogram"), &doc(changes.clone())).expect_err("it should fail");
        assert!(
            problems[0].message.contains("a histogram") && problems[0].path.ends_with(at),
            "{problems:?}"
        );
        run(file("column"), &doc(changes)).unwrap();
    }
    let changes = json!([{"slide": 1, "charts": {"H": {"alt": "Other"}}}]);
    run(file("histogram"), &doc(changes)).unwrap();
}

#[test]
fn the_calculated_bars_of_a_waterfall_are_not_taken_for_data() {
    let file = render(
        json!({"kheru": 1, "slides": [{"title": "T", "chart": {"name": "W", "kind": "waterfall", "alt": "x",
            "categories": ["a", "b"], "series": [{"values": [5, -2]}]}}]})
        .to_string()
        .as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"))
    .pptx;
    let changes =
        json!([{"slide": 1, "charts": {"W": {"series": [{"values": [6, -2]}], "alt": "y"}}}]);
    let problems = run(file.clone(), &doc(changes)).expect_err("it should fail");
    assert!(
        problems[0]
            .message
            .contains("worked out from other numbers")
            && problems[0].path.ends_with("/charts/W/series"),
        "{problems:?}"
    );
    // Other names would leave the labels and the workbook behind.
    let changes = json!([{"slide": 1, "charts": {"W": {"categories": ["c", "d"]}}}]);
    let problems = run(file.clone(), &doc(changes)).expect_err("it should fail");
    assert!(
        problems[0].path.ends_with("/charts/W/categories"),
        "{problems:?}"
    );
    // As many series as the file has are no better.
    let all: Vec<_> = (0..7).map(|_| json!({"values": [1, 2]})).collect();
    let changes = json!([{"slide": 1, "charts": {"W": {"series": all}}}]);
    run(file.clone(), &doc(changes)).expect_err("it should fail");
    // Its description can be changed.
    run(
        file,
        &doc(json!([{"slide": 1, "charts": {"W": {"alt": "y"}}}])),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
}

/// A chart of somebody else may have its only series in the third column; a
/// formula that counts something else in its workbook does not matter.
#[test]
fn only_the_cells_a_chart_shows_make_it_a_histogram() {
    let file = render(
        json!({"kheru": 1, "slides": [{"title": "T", "chart": {"name": "H", "kind": "histogram", "alt": "x",
            "series": [{"values": [1, 2, 9]}]}}]})
        .to_string()
        .as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"))
    .pptx;
    let mut package = common::sound(&file);
    let book = package
        .names()
        .find(|n| n.ends_with(".xlsx"))
        .unwrap()
        .to_owned();
    let mut inner = kheru_ooxml::opc::Package::read(
        package.get(&book).unwrap().data.as_slice(),
        &kheru_ooxml::Limits::default(),
    )
    .unwrap();
    let sheet = inner
        .names()
        .find(|n| n.contains("/worksheets/"))
        .unwrap()
        .to_owned();
    let xml = common::text(&inner, &sheet).replace("<f>COUNT", "<f>SUM");
    assert!(xml.contains("<f>SUM"));
    let xml = xml.replacen(
        "</sheetData>",
        "<row r=\"99\"><c r=\"H99\"><f>COUNTIF(A1:A3,1)</f><v>1</v></c></row></sheetData>",
        1,
    );
    inner.get_mut(&sheet).unwrap().data = xml.into_bytes();
    package.get_mut(&book).unwrap().data = inner.write().unwrap();
    let changes = json!([{"slide": 1, "charts": {"H": {"categories": ["a", "b", "c"], "series": [{"values": [1, 2, 3]}]}}}]);
    run(package.write().unwrap(), &doc(changes)).unwrap_or_else(|p| panic!("{p:?}"));
}

/// The diagram of a slide: what it holds and the drawing of it.
fn art(pkg: &Package, slide: &str) -> [(Element, String); 2] {
    ["Data", "Drawing"].map(|n| {
        let rels = pkg.rels(slide).unwrap();
        let rel = rels
            .iter()
            .find(|r| r.rel_type.ends_with(&format!("diagram{n}")))
            .unwrap();
        let part = pkg.target(slide, &rel.id).unwrap();
        let root = pkg.xml(&part, &kheru_ooxml::Limits::default()).unwrap();
        (root, text(pkg, &part))
    })
}

/// `with_diagram` with something exchanged in what the diagram holds.
fn diagram_with(old: &str, new: &str) -> Vec<u8> {
    let mut pkg = Package::read(&with_diagram(), &kheru_ooxml::Limits::default()).unwrap();
    let part = "/ppt/diagrams/data1.xml";
    let kind = pkg.get(part).unwrap().content_type.clone();
    let xml = text(&pkg, part);
    assert!(xml.contains(old), "{xml}");
    pkg.put_xml(part, &kind, xml.replacen(old, new, 1)).unwrap();
    pkg.write().unwrap()
}

fn boxes(tree: Value) -> Value {
    doc(json!([{"slide": 2, "diagrams": {"Steps": {"tree": tree, "alt": "New steps"}}}]))
}

/// What PowerPoint writes about the shapes of the first box and the second.
const DRAWN: &str = r#"<dgm:pt modelId="{A}" type="pres"><dgm:prSet presAssocID="{00000000-0000-0000-0000-000000000002}" presName="node"/><dgm:spPr/></dgm:pt><dgm:pt modelId="{B}" type="pres"><dgm:prSet presAssocID="{00000000-0000-0000-0000-000000000003}" presName="node"/><dgm:spPr><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></dgm:spPr></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="{C}" type="presOf" srcId="{00000000-0000-0000-0000-000000000002}" destId="{A}" srcOrd="0" destOrd="0"/><dgm:cxn modelId="{D}" type="presOf" srcId="{00000000-0000-0000-0000-000000000003}" destId="{B}" srcOrd="0" destOrd="0"/><dgm:cxn modelId="{E}" type="presParOf" srcId="{A}" destId="{B}" srcOrd="1" destOrd="0"/>"#;

#[test]
fn boxes_of_a_diagram_are_added_taken_away_and_put_in_order() {
    let file = diagram_with("</dgm:ptLst><dgm:cxnLst>", DRAWN);
    let tree = json!([{"name": "New", "children": ["Below", {"name": "Aide", "assistant": true}]}, "Build"]);
    let (pkg, said) = run(file, &boxes(tree.clone())).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(said.is_empty(), "{said:?}");
    let slide = &slides(&pkg)[1];
    assert!(text(&pkg, slide).contains("descr=\"New steps\""));
    let [(data, xml), (_, drawn)] = art(&pkg, slide);
    // The box that stays keeps its number and what was set on its shape.
    assert!(xml.contains("{00000000-0000-0000-0000-000000000003}") && xml.contains("C00000"));
    assert!(xml.contains("{D}"));
    // Nothing speaks of the one that went, and no old order is left.
    assert!(!xml.contains("{00000000-0000-0000-0000-000000000002}") && !xml.contains("Plan"));
    assert!(!xml.contains("{A}") && !xml.contains("{C}") && !xml.contains("presParOf"));
    // Every connection joins points that are there, and no number is twice.
    let (mut ids, mut ends) = (Vec::new(), Vec::new());
    data.walk(&mut |e| {
        ids.extend(e.attr("modelId").map(str::to_owned));
        for k in ["srcId", "destId", "parTransId", "sibTransId", "cxnId"] {
            ends.extend(e.attr(k).map(str::to_owned));
        }
    });
    let all: std::collections::BTreeSet<&String> = ids.iter().collect();
    assert_eq!(all.len(), ids.len());
    assert!(ends.iter().all(|e| all.contains(e)), "{ends:?}");
    for word in ["New", "Below", "Aide", "Build"] {
        assert!(drawn.contains(&format!(">{word}<")), "{word}: {drawn}");
    }
    // It reads back as it was written.
    let out = pkg.write().unwrap();
    let kept = kheru::diagrams(&out, &Limits::default()).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].slide, kept[0].name.as_str()), (2, "Steps"));
    let read = kept[0].tree.as_ref().unwrap();
    assert_eq!(read[0].name, "New");
    assert_eq!(read[0].children[1].assistant, Some(true));
    assert_eq!(read[1].name, "Build");
    // The viewer draws it and says that this is not the last word.
    let pages = kheru_view::draw(
        &out,
        &kheru_view::Options::default(),
        &kheru_view::Limits::default(),
    )
    .unwrap();
    let notes: Vec<&String> = pages.iter().flat_map(|p| &p.notes).collect();
    assert!(
        notes.len() == 1 && notes[0].contains("PowerPoint"),
        "{notes:?}"
    );
    // Again on what came out: the same numbers are not given twice.
    let (pkg, _) = run(out, &boxes(json!(["One", "Build", "New", "Build"]))).unwrap();
    let kept = kheru::diagrams(&pkg.write().unwrap(), &Limits::default()).unwrap();
    let names: Vec<&str> = kept[0]
        .tree
        .as_ref()
        .unwrap()
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, ["One", "Build", "New", "Build"]);
}

#[test]
fn a_copy_gets_boxes_of_its_own() {
    let change = doc(json!([{"slide": 2, "copy": true,
        "diagrams": {"Steps": {"tree": ["Only"], "alt": "One step"}}}]));
    let (pkg, _) = run(with_diagram(), &change).unwrap_or_else(|p| panic!("{p:?}"));
    let all = slides(&pkg);
    for (slide, has, not) in [
        (&all[1], ">Build<", ">Only<"),
        (&all[2], ">Only<", ">Build<"),
    ] {
        for (_, xml) in art(&pkg, slide) {
            assert!(xml.contains(has) && !xml.contains(not));
        }
    }
}

#[test]
fn a_box_is_renamed_and_the_rest_changed_at_once() {
    let change = doc(json!([{"slide": 2, "replace": {"Build": "Ship"},
        "diagrams": {"Steps": {"tree": ["Ship", "Sell"], "alt": "Two steps"}}}]));
    let (pkg, said) = run(with_diagram(), &change).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(said.is_empty(), "{said:?}");
    let [(_, xml), _] = art(&pkg, &slides(&pkg)[1]);
    let id = "modelId=\"{00000000-0000-0000-0000-000000000003}\"";
    assert!(xml.contains(id) && xml.contains(">Ship<") && xml.contains(">Sell<"));
}

#[test]
fn boxes_that_cannot_be_are_refused() {
    let fails = |file: Vec<u8>, change: &Value| {
        let p = run(file, change).expect_err("it should fail");
        assert_eq!(p.len(), 1, "{p:?}");
        format!("{}: {}", p[0].path, p[0].message)
    };
    let at = "/changes/0/diagrams/Steps/tree: ";
    for (tree, why) in [
        (json!([]), "at least one box"),
        (json!(vec!["x"; 501]), "up to 500 boxes"),
    ] {
        let said = fails(with_diagram(), &boxes(tree));
        assert!(said.starts_with(at) && said.contains(why), "{said}");
    }
    let both =
        doc(json!([{"slide": 2, "diagrams": {"Steps": {"tree": ["a"], "source": "graph TD; A"}}}]));
    assert!(fails(with_diagram(), &both).contains("no source"));
    let other = doc(json!([{"slide": 2, "diagrams": {"Costs": {"tree": ["a"]}}}]));
    assert!(fails(with_diagram(), &other).contains("no SmartArt graphic"));
    // Boxes in a ring, and a box that hangs on two others.
    let one = "{00000000-0000-0000-0000-000000000001}";
    let two = "{00000000-0000-0000-0000-000000000002}";
    for from in [two, "{00000000-0000-0000-0000-000000000003}"] {
        let ring = format!(
            "<dgm:cxnLst><dgm:cxn modelId=\"{{F}}\" srcId=\"{from}\" destId=\"{two}\" srcOrd=\"0\" destOrd=\"0\"/>"
        );
        let file = diagram_with("<dgm:cxnLst>", &ring);
        assert!(
            kheru::diagrams(&file, &Limits::default())
                .unwrap()
                .is_empty()
        );
        assert!(fails(file, &boxes(json!(["a"]))).contains("ring"));
    }
    let twice = diagram_with(two, one);
    assert!(fails(twice, &boxes(json!(["a"]))).contains("as PowerPoint writes them"));
}

#[test]
fn a_box_that_an_effect_moves_is_not_taken_away() {
    let mut pkg = Package::read(&with_diagram(), &kheru_ooxml::Limits::default()).unwrap();
    let slide = slides(&pkg)[1].clone();
    let kind = pkg.get(&slide).unwrap().content_type.clone();
    let timing = r#"</p:cSld><p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:set><p:cBhvr><p:cTn id="2" dur="1"/><p:tgtEl><p:spTgt spid="99"><p:graphicEl><a:dgm id="{00000000-0000-0000-0000-000000000003}"/></p:graphicEl></p:spTgt></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;
    let xml = text(&pkg, &slide).replace("</p:cSld>", timing);
    pkg.put_xml(&slide, &kind, xml).unwrap();
    let file = pkg.write().unwrap();
    let p = run(file.clone(), &boxes(json!(["Other"]))).unwrap_err();
    assert!(p[0].message.contains("effects"), "{p:?}");
    let (_, said) = run(file, &boxes(json!(["Build", "More"]))).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(
        said.iter().any(|p| p.message.contains("box by box")),
        "{said:?}"
    );
}

#[test]
fn exchanging_in_a_source_has_an_end() {
    let file = render(
        br#"{"kheru": 1, "slides": [{"title": "T", "content": {"type": "diagram", "name": "D", "source": "flowchart LR\n A-->B"}}]}"#,
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap()
    .pptx;
    // A gigabyte, and a source that is too long without any exchange; both
    // also as JSON.
    let long = |n: usize| "a".repeat(n);
    for (source, new) in [
        (long(5_000), "b".repeat(200_000)),
        (
            format!(r#"{{"x": ["{}"]}}"#, long(5_000)),
            "b".repeat(200_000),
        ),
        (long((1 << 20) + 1), "b".to_owned()),
    ] {
        let started = std::time::Instant::now();
        let change =
            json!([{"slide": 1, "diagrams": {"D": {"source": source, "replace": {"a": new}}}}]);
        let problems = run(file.clone(), &doc(change)).unwrap_err();
        assert!(
            problems
                .iter()
                .any(|p| p.message.contains("limited to 1048576")),
            "{problems:?}"
        );
        assert!(started.elapsed().as_secs() < 5);
    }
}

#[test]
fn a_diagram_in_place_of_a_shape_keeps_only_effects_on_the_whole() {
    let file = |animate: Value| {
        render(
            json!({"kheru": 1, "slides": [{"layout": "title_only", "title": "T", "elements": [
                {"type": "text", "name": "L", "x": 60, "y": 130, "width": 400, "height": 200,
                 "fill": "#EEEEEE", "content": [{"type": "list", "items": ["One", "Two"]}], "animate": animate}]}]})
            .to_string()
            .as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
    };
    let change = doc(json!([{"slide": 1, "diagrams": {"L": "flowchart LR\n A-->B"}}]));
    // Paragraph by paragraph: there are none any more.
    let problems = run(file(json!({"effect": "fade", "by": "paragraph"})), &change).unwrap_err();
    assert!(problems[0].message.contains("single parts"), "{problems:?}");
    assert!(problems[0].hint.is_some());
    // As a whole it goes on, without a word about its text.
    let (pkg, _) = run(file(json!("fade")), &change).unwrap();
    let xml = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(xml.contains("<p:spTgt"), "{xml}");
    assert!(!xml.contains("bldP"), "{xml}");
}
