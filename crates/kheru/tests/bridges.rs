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
            // Empty cells are not written: each has its place in the row.
            let mut row = Vec::new();
            for c in r.elements() {
                let formula = c.child(ns::S, "f").map(|f| f.text());
                let value = c.child(ns::S, "v").map_or_else(|| c.text(), |v| v.text());
                let at = usize::from(c.attr("r").unwrap().as_bytes()[0] - b'A');
                row.resize(at, (String::new(), None));
                row.push((value, formula));
            }
            row
        })
        .collect()
}

/// The numbers of a column of the workbook, found by its name.
fn column(pkg: &Package, name: &str) -> Vec<f64> {
    let rows = rows(pkg);
    let at = rows[0].iter().position(|c| c.0 == name).expect(name);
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
    // Keynote reads no texts from the workbook: the numbers on the bars are
    // also there as values, but not those of the filler beside them.
    assert_eq!(chart.matches(r#"<c:showVal val="1"/>"#).count(), 2);
    assert!(!rest.contains(r#"<c:showVal val="1"/>"#), "{rest}");

    let (pkg, _) = done(&funnel(json!({"percent": true})));
    assert_eq!(column(&pkg, "Share")[0], 1.0);
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.contains("<a:t>43%</a:t>"));
    // The value of the bar would be another number than its share.
    assert!(!chart.contains(r#"<c:showVal val="1"/>"#), "{chart}");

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

#[test]
fn the_workbook_holds_what_was_given() {
    // 0.1 + 0.2 is a little more than 0.3 in a machine; nobody gave that.
    let (pkg, _) = done(&waterfall(&json!([0.1, 0.2, 0.3, null]), &json!(["d"])));
    let rows = rows(&pkg);
    let given: Vec<&str> = rows[1..4].iter().map(|r| r[1].0.as_str()).collect();
    assert_eq!(given, ["0.1", "0.2", "0.3"]);
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.contains("<a:t>+0,2</a:t>"), "{chart}");
}

#[test]
fn a_step_without_a_value_stays_where_the_others_are() {
    // So the bars are the same before and after Excel works them out.
    let (pkg, _) = done(&waterfall(&json!([10, null, 5, null]), &json!(["d"])));
    assert_eq!(column(&pkg, "Level"), [10.0, 10.0, 15.0, 15.0]);
    assert_eq!(column(&pkg, "Base"), [0.0, 10.0, 10.0, 0.0]);
    assert_eq!(column(&pkg, "Labels"), [10.0, 10.0, 15.0, 15.0]);
}

#[test]
fn formats_belong_to_what_is_shown() {
    let funnel = json!({"kind": "funnel", "alt": "x", "categories": ["a", "b"], "format": "0.0",
                        "labels": {"percent": true, "format": "0.0%"}, "series": [{"values": [8, 3]}]});
    let (pkg, _) = done(&funnel);
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.contains("<a:t>37,5%</a:t>"), "{chart}");

    // Values that three places would make nothing of.
    let small = json!({"kind": "funnel", "alt": "x", "categories": ["a", "b"],
                       "series": [{"values": [0.0004, 0.00012]}]});
    let (pkg, _) = done(&small);
    assert!(text(&pkg, "/ppt/charts/chart1.xml").contains("0,00012"));

    // A colour stands before the sign; what is within quotes divides nothing.
    let with = |format: &str| {
        let mut chart = waterfall(&json!([10, -3, 1, null]), &json!(["d"]));
        chart["format"] = json!(format);
        run(&chart)
    };
    let book = |pkg: &Package| {
        let books = pkg.targets_by_type("/ppt/charts/chart1.xml", ns::rel::PACKAGE);
        let limits = kheru_ooxml::Limits::default();
        let book = Package::read(&pkg.get(&books[0]).unwrap().data, &limits).unwrap();
        text(&book, "/xl/styles.xml")
    };
    let (pkg, _) = with("[Red]0").unwrap();
    assert!(
        book(&pkg).contains("[Red]+0;[Red]-0;[Red]0"),
        "{}",
        book(&pkg)
    );
    // A sign that is there already is not doubled, wherever it stands.
    for (format, label) in [
        ("\"+\"0", "+10"),
        ("\\+0", "+10"),
        ("$ +0", "$ +10"),
        ("+$0", "+$10"),
    ] {
        let (pkg, _) = with(format).unwrap();
        let chart = text(&pkg, "/ppt/charts/chart1.xml");
        assert!(
            chart.contains(&format!("<a:t>{label}</a:t>")),
            "{format}: {chart}"
        );
        assert!(
            chart.contains(&format!("<a:t>{}</a:t>", label.replace("+10", "-3"))),
            "{format}: {chart}"
        );
    }
    let (pkg, _) = with("0\"a;b\"").unwrap();
    assert!(text(&pkg, "/ppt/charts/chart1.xml").contains("<a:t>+10a;b</a:t>"));
    for bad in ["0\"a", "[Red0", "0]", "0;0;0;0;0", "0\\"] {
        assert!(with(bad).is_err(), "{bad}");
    }
}

#[test]
fn colours_and_shares_that_say_nothing_are_told() {
    let mut chart = waterfall(&json!([10, -3, 1, null]), &json!(["d"]));
    chart["colors"] = json!(["good", "bad", "accent1", "accent2"]);
    assert_eq!(done(&chart).1[0].path, "/slides/0/chart/colors/3");
    let funnel = json!({"kind": "funnel", "alt": "x", "categories": ["a", "b"], "labels": {"percent": true},
                        "colors": ["accent1", "accent2"], "series": [{"values": [0, 3]}]});
    let warnings = done(&funnel).1;
    let told: Vec<&str> = warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(
        told,
        [
            "/slides/0/chart/series/0/values/0",
            "/slides/0/chart/colors/1"
        ]
    );
}

#[test]
fn many_wrong_totals_take_no_time() {
    let long = "x".repeat(58);
    let names =
        |mark: &str| -> Vec<String> { (0..1600).map(|i| format!("{long}{mark}{i:05}")).collect() };
    let begun = std::time::Instant::now();
    let mut chart = json!({"kind": "waterfall", "alt": "x", "categories": names(""), "totals": names("q"),
                           "series": [{"values": vec![1; 1600]}]});
    assert!(run(&chart).is_err());
    chart["totals"] = json!(vec!["a"; 1601]);
    let problems = run(&chart).unwrap_err();
    assert_eq!(problems[0].path, "/slides/0/chart/totals");
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

#[test]
fn a_filled_radar_tells_that_it_has_no_markers() {
    let radar = |filled: bool| {
        json!({"kind": "radar", "alt": "x", "categories": ["a", "b", "c"], "filled": filled,
               "markers": true, "series": [{"name": "N", "values": [1, 2, 3]}]})
    };
    let told = |filled| {
        let (_, warnings) = done(&radar(filled));
        warnings
            .iter()
            .filter(|w| w.path.ends_with("/markers"))
            .count()
    };
    assert_eq!((told(true), told(false)), (1, 0));
}

/// A label in a slice is light or dark as the slice asks for it; one that
/// has no room there stands beside the pie, in the colour of other text.
#[test]
fn labels_of_a_pie_can_be_read_wherever_they_stand() {
    for (theme, dark) in [("kheru", false), ("midnight", true)] {
        let json = serde_json::json!({"kheru": 1, "theme": theme, "slides": [{"title": "T", "content": {
            "type": "chart", "kind": "pie", "categories": ["Big", "A long name for a slice", "Tiny one"],
            "series": [{"values": [85, 12, 3]}], "legend": "none",
            "labels": {"percent": true, "category": true, "value": false}}}]});
        let out = kheru::render(
            json.to_string().as_bytes(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        let xml = text(&sound(&out.pptx), "/ppt/charts/chart1.xml");
        let labels: Vec<&str> = xml.split("<c:dLbl>").skip(1).collect();
        assert_eq!(labels.len(), 2, "{xml}");
        assert!(labels[0].contains(r#"<c:idx val="0"/>"#) && labels[0].contains("\"inEnd\""));
        let ink = if dark { "111827" } else { "FFFFFF" };
        assert!(labels[0].contains(ink), "{theme}: {}", labels[0]);
        // The narrow one has no colour of its own, like the rest.
        let (narrow, rest) = labels[1].split_once("</c:dLbl>").unwrap();
        assert!(narrow.contains("\"bestFit\"") && narrow.contains(r#"<c:idx val="2"/>"#));
        assert!(rest.contains("\"outEnd\"") && rest.contains("showLeaderLines"));
        assert!(!labels[1].contains("111827") && !labels[1].contains("FFFFFF"));
    }
}

/// LibreOffice takes the look of a footer from the layout, and only if
/// there is text in it.
#[test]
fn the_footer_stands_in_master_and_layouts_too() {
    let json = br#"{"kheru": 1, "footer": {"text": "Project & more"}, "slides": [{"title": "T", "content": ["One"]}]}"#;
    let out = kheru::render(json, &Default::default(), &Default::default()).unwrap();
    let file = sound(&out.pptx);
    for part in [
        "/ppt/slides/slide1.xml",
        "/ppt/slideMasters/slideMaster1.xml",
        "/ppt/slideLayouts/slideLayout3.xml",
    ] {
        assert!(text(&file, part).contains("<a:t>Project &amp; more</a:t>"));
    }
}
