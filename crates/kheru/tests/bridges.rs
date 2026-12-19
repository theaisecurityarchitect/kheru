//! Waterfall and funnel charts.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use serde_json::{Value, json};

fn run(chart: &Value) -> Result<(Package, Vec<Problem>), Vec<Problem>> {
    let doc = json!({"kheru": 1, "lang": "de-DE", "slides": [{"title": "T", "chart": chart}]});
    match render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    ) {
        Ok(out) => Ok((sound(&out.pptx), out.warnings)),
        Err(f) => Err(f.problems),
    }
}

fn done(chart: &Value) -> (Package, Vec<Problem>) {
    run(chart).unwrap_or_else(|p| panic!("{p:?}"))
}

/// The rows of the workbook: the value of each cell, and the formula if
/// there is one.
fn rows(pkg: &Package) -> Vec<Vec<(String, Option<String>)>> {
    let books = pkg.targets_by_type("/ppt/charts/chart1.xml", ns::rel::PACKAGE);
    let limits = kheru_ooxml::Limits::default();
    let book = Package::read(&pkg.get(&books[0]).unwrap().data, &limits).unwrap();
    let sheet = book.xml("/xl/worksheets/sheet1.xml", &limits).unwrap();
    let data = sheet.path(ns::S, &["sheetData"]).unwrap();
    data.elements()
        .map(|r| {
            r.elements()
                .map(|c| {
                    let formula = c.child(ns::S, "f").map(|f| f.text());
                    let value = c.child(ns::S, "v").map_or_else(|| c.text(), |v| v.text());
                    (value, formula)
                })
                .collect()
        })
        .collect()
}

/// The numbers of a column of the workbook, found by its name.
fn column(pkg: &Package, name: &str) -> Vec<f64> {
    let rows = rows(pkg);
    // The corner is empty and not written.
    let at = rows[0].iter().position(|c| c.0 == name).expect(name) + 1;
    rows[1..]
        .iter()
        .map(|r| (r[at].0.parse::<f64>().unwrap() * 1e6).round() / 1e6)
        .collect()
}

fn waterfall(values: &Value, totals: &Value) -> Value {
    json!({"kind": "waterfall", "alt": "x", "categories": ["a", "b", "c", "d"],
           "series": [{"name": "N", "values": values}], "totals": totals})
}

#[test]
fn a_total_is_worked_out_and_the_bars_hang_between_the_levels() {
    let (pkg, warnings) = done(&waterfall(
        &json!([42.5, -12.3, 1.5, null]),
        &json!(["a", "d"]),
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(column(&pkg, "N"), [42.5, -12.3, 1.5, 31.7]);
    assert_eq!(column(&pkg, "Level"), [42.5, 30.2, 31.7, 31.7]);
    assert_eq!(column(&pkg, "Base"), [0.0, 30.2, 30.2, 0.0]);
    assert_eq!(column(&pkg, "Increase"), [0.0, 0.0, 1.5, 0.0]);
    assert_eq!(column(&pkg, "Decrease"), [0.0, 12.3, 0.0, 0.0]);
    assert_eq!(column(&pkg, "Total"), [42.5, 0.0, 0.0, 31.7]);
    assert_eq!(column(&pkg, "Labels"), [42.5, 42.5, 31.7, 31.7]);
    let rows = rows(&pkg);
    // What was given is a number, the rest comes from it.
    assert_eq!(rows[2][1].1, None);
    assert_eq!(rows[2][2].1.as_deref(), Some("C2+B3"));
    assert_eq!(rows[4][1].1.as_deref(), Some("C4"));
    assert_eq!(rows[4][2].1.as_deref(), Some("B5"));
    // The labels say what a step changes, in the language of the deck, and
    // are tied to the cells.
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    for label in ["42,5", "-12,3", "+1,5", "31,7"] {
        assert!(chart.contains(&format!("<a:t>{label}</a:t>")), "{label}");
    }
    assert!(chart.contains("<c15:f>Sheet1!$B$2:$B$5</c15:f>"), "{chart}");
}

#[test]
fn a_bar_that_crosses_zero_is_two_that_meet_there() {
    let (pkg, _) = done(&waterfall(&json!([300, -500, -120, 700]), &json!(["a"])));
    assert_eq!(column(&pkg, "Base"), [0.0, 0.0, -200.0, 0.0]);
    assert_eq!(column(&pkg, "Decrease"), [0.0, 300.0, 0.0, 0.0]);
    assert_eq!(
        column(&pkg, "Decrease below zero"),
        [0.0, -200.0, -120.0, 0.0]
    );
    assert_eq!(column(&pkg, "Increase"), [0.0, 0.0, 0.0, 380.0]);
    assert_eq!(column(&pkg, "Increase below zero"), [0.0, 0.0, 0.0, -320.0]);
}

#[test]
fn what_does_not_add_up_is_told() {
    // A total the steps do not lead to, and a step without a value.
    let (_, warnings) = done(&waterfall(&json!([100, -30, null, 71]), &json!(["a", "d"])));
    let told: Vec<_> = warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(
        told,
        [
            "/slides/0/chart/series/0/values/2",
            "/slides/0/chart/series/0/values/3"
        ]
    );
    assert!(warnings[1].message.contains("lead to 70"), "{warnings:?}");
    // A total that does not exist.
    let problems = run(&waterfall(&json!([1, 2, 3, 4]), &json!(["e"]))).unwrap_err();
    assert_eq!(problems[0].path, "/slides/0/chart/totals/0");
    // Sums that leave what a number can hold.
    let problems = run(&waterfall(&json!([1e100, 1e100, 0, 0]), &json!([]))).unwrap_err();
    assert!(problems[0].message.contains("too large"), "{problems:?}");
    // More than one series.
    let problems = run(&json!({"kind": "funnel", "alt": "x", "categories": ["a"],
                               "series": [{"values": [1]}, {"values": [1]}]}))
    .unwrap_err();
    assert_eq!(problems[0].path, "/slides/0/chart/series");
}

#[test]
fn what_these_charts_do_not_use_is_told() {
    let (_, warnings) = done(
        &json!({"kind": "funnel", "alt": "x", "categories": ["a", "b"], "totals": ["a"],
                "legend": "top", "stacking": "percent", "x_axis": {"title": "y"},
                "series": [{"values": [3, null], "trendline": "linear", "labels": {"position": "above"}}]}),
    );
    let told: Vec<_> = warnings
        .iter()
        .map(|w| w.path.trim_start_matches("/slides/0/chart/"))
        .collect();
    for path in [
        "totals",
        "legend",
        "stacking",
        "x_axis",
        "series/0/trendline",
        "series/0/labels/position",
        "series/0/values/1",
    ] {
        assert!(told.contains(&path), "{path}: {told:?}");
    }
    let (_, warnings) = done(
        &json!({"kind": "column", "alt": "x", "categories": ["a"], "totals": ["a"], "series": [{"values": [3]}]}),
    );
    assert_eq!(warnings[0].path, "/slides/0/chart/totals");
}

#[test]
fn a_funnel_stands_in_the_middle() {
    let funnel = |labels: Value| {
        json!({"kind": "funnel", "alt": "x", "categories": ["a", "b", "c"], "labels": labels,
               "series": [{"name": "N", "values": [12400, 5300, 20]}]})
    };
    let (pkg, warnings) = done(&funnel(json!(true)));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(column(&pkg, "Base"), [0.0, 3550.0, 6190.0]);
    assert_eq!(column(&pkg, "Bar"), [12400.0, 5300.0, 20.0]);
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.contains("<a:t>12.400</a:t>"), "{chart}");
    // The number that does not fit stands beside its bar, and only there.
    let rest = chart.split("<c:ser>").last().unwrap();
    assert!(rest.contains("<a:t>20</a:t>") && rest.contains("<c:v>Rest</c:v>"));
    assert_eq!(chart.matches("<a:t>20</a:t>").count(), 1);

    let (pkg, _) = done(&funnel(json!({"percent": true})));
    assert_eq!(column(&pkg, "Share")[0], 1.0);
    assert!(text(&pkg, "/ppt/charts/chart1.xml").contains("<a:t>43%</a:t>"));

    let (pkg, _) = done(&funnel(json!(false)));
    assert!(!text(&pkg, "/ppt/charts/chart1.xml").contains("c:dLbls"));

    for values in [json!([3, -1, 0]), json!([0, 0, 0])] {
        let bad = json!({"kind": "funnel", "alt": "x", "categories": ["a", "b", "c"],
                         "series": [{"values": values}]});
        assert!(run(&bad).is_err());
    }
}

#[test]
fn the_bars_come_category_by_category() {
    let mut chart = waterfall(&json!([5, -2, 1, null]), &json!(["a", "d"]));
    chart["animate"] = json!({"effect": "wipe", "by": "series"});
    let (pkg, _) = done(&chart);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(slide.contains(r#"bldStep="category""#), "{slide}");
    assert!(!slide.contains(r#"bldStep="series""#), "{slide}");
}
