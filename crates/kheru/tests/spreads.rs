//! Histograms and box plots.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use serde_json::{Value, json};

fn run(chart: &Value) -> Result<(Package, Vec<Problem>), Vec<Problem>> {
    let doc = json!({"kheru": 1, "lang": "de-DE", "slides": [{"title": "T", "chart": chart}]});
    let bytes = doc.to_string();
    match render(bytes.as_bytes(), &Assets::new(), &Limits::default()) {
        Ok(out) => Ok((sound(&out.pptx), out.warnings)),
        Err(f) => Err(f.problems),
    }
}

fn done(chart: &Value) -> (Package, Vec<Problem>) {
    run(chart).unwrap_or_else(|p| panic!("{p:?}"))
}

/// A column of the workbook: its values and their formulas, by its name.
fn column(pkg: &Package, name: &str) -> Vec<(String, String)> {
    let books = pkg.targets_by_type("/ppt/charts/chart1.xml", ns::rel::PACKAGE);
    let limits = kheru_ooxml::Limits::default();
    let book = Package::read(&pkg.get(&books[0]).unwrap().data, &limits).unwrap();
    let sheet = book.xml("/xl/worksheets/sheet1.xml", &limits).unwrap();
    let data = sheet.path(ns::S, &["sheetData"]).unwrap();
    let mut letter = None;
    let mut out = Vec::new();
    for row in data.elements() {
        for c in row.elements() {
            let at = c.attr("r").unwrap();
            let at = at.trim_end_matches(|c: char| c.is_ascii_digit());
            let value = c.child(ns::S, "v").map_or_else(|| c.text(), |v| v.text());
            let formula = c.child(ns::S, "f").map(|f| f.text()).unwrap_or_default();
            if letter.as_deref() == Some(at) {
                out.push((value, formula));
            } else if letter.is_none() && value == name {
                letter = Some(at.to_owned());
            }
        }
    }
    assert!(letter.is_some(), "no column {name}");
    out
}

fn numbers(pkg: &Package, name: &str) -> Vec<f64> {
    let all = column(pkg, name).into_iter();
    all.map(|(v, _)| (v.parse::<f64>().unwrap() * 1e6).round() / 1e6)
        .collect()
}

/// The names of the ranges of a histogram and how many values each has.
fn ranges(chart: &Value) -> Vec<(String, f64)> {
    let (pkg, warnings) = done(chart);
    assert!(warnings.is_empty(), "{warnings:?}");
    let limits = kheru_ooxml::Limits::default();
    let xml = pkg.xml("/ppt/charts/chart1.xml", &limits).unwrap();
    let series = xml
        .path(ns::C, &["chart", "plotArea", "barChart", "ser"])
        .unwrap();
    let texts = |path: &[&str]| -> Vec<String> {
        let cache = series.path(ns::C, path).unwrap();
        let points = cache.children_named(ns::C, "pt");
        points
            .map(|p| p.child(ns::C, "v").unwrap().text())
            .collect()
    };
    let counts = texts(&["val", "numRef", "numCache"]);
    let names = texts(&["cat", "strRef", "strCache"]);
    let counts = counts.iter().map(|c| c.parse().unwrap());
    names.into_iter().zip(counts).collect()
}

fn histogram(values: &Value, more: &Value) -> Value {
    let mut chart = json!({"kind": "histogram", "alt": "x",
                           "series": [{"name": "N", "values": values}]});
    for (k, v) in more.as_object().unwrap() {
        chart[k] = v.clone();
    }
    chart
}

fn pairs(list: &[(&str, f64)]) -> Vec<(String, f64)> {
    list.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect()
}

#[test]
fn whole_numbers_fall_into_ranges_named_by_their_first_and_last() {
    let values = json!([3, 9, 10, 19, 20, 29, 30, null]);
    assert_eq!(
        ranges(&histogram(&values, &json!({"bin_width": 10}))),
        pairs(&[("0–9", 2.0), ("10–19", 2.0), ("20–29", 2.0), ("30–39", 1.0)])
    );
    // Marks keep a column each.
    assert_eq!(
        ranges(&histogram(
            &json!([1, 2, 2, 3, 3, 3, 5]),
            &json!({"bin_width": 1})
        )),
        pairs(&[("1", 1.0), ("2", 2.0), ("3", 3.0), ("4", 0.0), ("5", 1.0)])
    );
}

#[test]
fn a_value_at_an_end_belongs_to_the_range_that_begins_there() {
    // 0.3 is not three times 0.1 in a computer.
    let values = json!([0.1, 0.15, 0.2, 0.3, 0.35, 0.4]);
    assert_eq!(
        ranges(&histogram(&values, &json!({"bin_width": 0.1}))),
        pairs(&[("0,1–0,2", 2.0), ("0,2–0,3", 1.0), ("0,3–0,4", 3.0)])
    );
    let below = histogram(&json!([-7.5, -2.0, 0.0, 4.0]), &json!({"bin_width": 5}));
    assert_eq!(
        ranges(&below),
        pairs(&[("-10 – -5", 1.0), ("-5 – 0", 1.0), ("0 – 5", 2.0)])
    );
}

#[test]
fn as_many_ranges_as_asked_for() {
    let values: Vec<f64> = (0..97).map(|i| f64::from(i) * 0.37 + 2.0).collect();
    for n in [1, 2, 3, 7, 10, 41, 100] {
        let all = ranges(&histogram(&json!(values), &json!({"bins": n})));
        assert_eq!(all.len(), n, "{all:?}");
        assert_eq!(all.iter().map(|r| r.1).sum::<f64>(), 97.0);
        assert!(all[0].1 > 0.0 && all[n - 1].1 > 0.0, "{n}: {all:?}");
        let mut names: Vec<_> = all.iter().map(|r| &r.0).collect();
        names.dedup();
        assert_eq!(names.len(), n, "{names:?}");
    }
    // More ranges than whole numbers: the columns stay as many.
    let few = ranges(&histogram(&json!([1, 2, 3]), &json!({"bins": 5})));
    assert_eq!(few.len(), 5);
    let same = ranges(&histogram(&json!([4, 4, 4]), &json!({"bins": 2})));
    assert_eq!(same.iter().map(|r| r.1).sum::<f64>(), 3.0);
}

#[test]
fn ranges_that_suit_the_values_are_found_for_every_size() {
    for size in [1e-9, 1e-3, 1.0, 12.5, 1e6, 1e12, 1e50] {
        let values: Vec<f64> = (0..200)
            .map(|i| f64::from(i * 7919 % 200) * f64::from(i % 5 + 1) * size)
            .collect();
        let all = ranges(&histogram(&json!(values), &json!({})));
        assert!((3..=31).contains(&all.len()), "{size}: {all:?}");
        assert_eq!(all.iter().map(|r| r.1).sum::<f64>(), 200.0);
    }
    for same in [json!([5]), json!([2.5, 2.5]), json!([0]), json!([-0.1])] {
        let all = ranges(&histogram(&same, &json!({})));
        assert_eq!(all.len(), 1, "{all:?}");
    }
    // One that is far from all others does not make the rest one column.
    let mut far: Vec<f64> = (0..100).map(|i| f64::from(i) / 10.0).collect();
    far.push(1000.0);
    assert!(ranges(&histogram(&json!(far), &json!({}))).len() > 10);
}

#[test]
fn the_workbook_of_a_histogram_counts_itself() {
    let (pkg, _) = done(&histogram(
        &json!([0.5, null, 1.5, 2.0]),
        &json!({"bin_width": 1}),
    ));
    let values: Vec<_> = column(&pkg, "Values").into_iter().map(|v| v.0).collect();
    assert_eq!(values, ["0.5", "1.5", "2"]);
    let counted = column(&pkg, "N");
    assert_eq!(counted[0].0, "1");
    assert_eq!(counted[0].1, "COUNTIF(B$2:B$5,\"<\"&1)");
    assert_eq!(counted[1].1, "COUNTIF(B$2:B$5,\">=\"&1)");
    // In between both ends count; the workbook keeps fifteen digits.
    for (values, more) in [
        (
            json!([0.8, 1.0, 1.5, 2.8000000000000003]),
            json!({"bin_width": 0.4}),
        ),
        (json!([1.0, 1.1, 5.0 / 3.0, 2.2, 3.1]), json!({"bins": 7})),
        (json!([5.0 / 3.0]), json!({"bins": 1})),
    ] {
        let (pkg, _) = done(&histogram(&values, &more));
        let list: Vec<f64> = serde_json::from_value(values).unwrap();
        for (shown, formula) in column(&pkg, "N") {
            let met = list.iter().filter(|v| {
                let mut ends = formula.split("\"&").skip(1);
                let end = |t: &str| -> f64 { t.split([',', ')']).next().unwrap().parse().unwrap() };
                let from = formula.contains("\">=").then(|| end(ends.next().unwrap()));
                let to = formula.contains("\"<").then(|| end(ends.next().unwrap()));
                for edge in from.iter().chain(&to) {
                    assert_eq!(format!("{edge:.14e}").parse::<f64>().unwrap(), *edge);
                }
                from.is_none_or(|f| **v >= f) && to.is_none_or(|t| **v < t)
            });
            assert_eq!(met.count().to_string(), shown, "{formula}");
        }
    }
}

#[test]
fn what_a_histogram_cannot_do_is_said() {
    let values = json!([1, 2, 3]);
    for (more, at, what) in [
        (json!({"bins": 3, "bin_width": 1}), "bin_width", "not both"),
        (json!({"bins": 0}), "bins", "1 to 100"),
        (json!({"bins": 101}), "bins", "1 to 100"),
        (json!({"bin_width": 0}), "bin_width", "above zero"),
        (json!({"bin_width": 0.001}), "bin_width", "more than 100"),
    ] {
        let p = run(&histogram(&values, &more)).err().unwrap();
        assert_eq!(p[0].path, format!("/slides/0/chart/{at}"));
        assert!(p[0].message.contains(what), "{p:?}");
    }
    for values in [json!([]), json!([null])] {
        assert!(run(&histogram(&values, &json!({}))).is_err());
    }
    let two = json!({"kind": "histogram", "series": [{"values": [1]}, {"values": [2]}]});
    assert!(run(&two).is_err());
    // Too far from zero for a range to have ends of its own.
    let p = run(&histogram(
        &json!([1e15, 1e15 + 1.0]),
        &json!({"bin_width": 0.5}),
    ));
    assert!(p.is_err());
    let (_, w) = done(&histogram(
        &values,
        &json!({"categories": ["a"], "hole": 50}),
    ));
    assert_eq!(w.len(), 2, "{w:?}");
    let (_, w) = done(&json!({"kind": "column", "alt": "x", "bins": 3,
                              "series": [{"values": [1, 2], "samples": [[1]]}]}));
    assert_eq!(w.len(), 2, "{w:?}");
}

#[test]
fn a_histogram_describes_itself() {
    let (pkg, _) = done(&json!({"kind": "histogram",
        "series": [{"name": "Days", "values": [1.5, 2.5, 2.6, 4.0]}], "bin_width": 1}));
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    let told = "histogram: Days; 4 values from 1,5 to 4,0, most of them (2) in 2–3";
    assert!(slide.contains(told), "{slide}");
}

fn boxes(samples: &Value) -> Value {
    json!({"kind": "box_plot", "alt": "x", "categories": ["a", "b"],
           "series": [{"name": "N", "samples": samples}]})
}

#[test]
fn a_box_shows_the_quarters_and_the_whiskers_end_at_values() {
    // The quarters of 1 to 11 lie at 3, 6 and 9, as QUARTILE.EXC says.
    let (pkg, w) = done(&boxes(&json!([
        [11, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, null],
        [-3, -1, 1, 2, 3, 4, 5, 40, -30]
    ])));
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(numbers(&pkg, "N"), [11.0, 9.0]);
    assert_eq!(numbers(&pkg, "First quarter"), [3.0, -2.0]);
    assert_eq!(numbers(&pkg, "Median"), [6.0, 2.0]);
    assert_eq!(numbers(&pkg, "Third quarter"), [9.0, 4.5]);
    assert_eq!(numbers(&pkg, "Lower end"), [1.0, -3.0]);
    assert_eq!(numbers(&pkg, "Upper end"), [11.0, 5.0]);
    assert_eq!(numbers(&pkg, "Base"), [3.0, 0.0]);
    // A half that crosses zero is two bars that meet there.
    assert_eq!(numbers(&pkg, "To the median"), [3.0, 2.0]);
    assert_eq!(numbers(&pkg, "To the median, below zero"), [0.0, -2.0]);
    assert_eq!(numbers(&pkg, "From the median"), [3.0, 2.5]);
    // The value farthest away comes first.
    assert_eq!(numbers(&pkg, "Beyond 1"), [40.0]);
    assert_eq!(numbers(&pkg, "Beyond 2"), [-30.0]);
    assert_eq!(column(&pkg, "Down")[0].1, "D2-C2");
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert_eq!(chart.matches("<c:errBars>").count(), 2);
    assert!(chart.contains("<c:minus><c:numRef><c:f>Sheet1!$H$2:$H$3</c:f>"));
    assert!(chart.contains("<c:plus><c:numRef><c:f>Sheet1!$I$2:$I$3</c:f>"));
}

#[test]
fn boxes_below_zero_hang_from_it() {
    let (pkg, _) = done(&boxes(&json!([
        [-9, -8, -7, -6, -5, -4, -3],
        [1, 1, 1, 1, 1]
    ])));
    assert_eq!(numbers(&pkg, "Base"), [-4.0, 1.0]);
    assert_eq!(numbers(&pkg, "From the median, below zero"), [-2.0, 0.0]);
    assert_eq!(numbers(&pkg, "To the median, below zero"), [-2.0, 0.0]);
    assert_eq!(numbers(&pkg, "To the median"), [0.0, 0.0]);
    // A box without height is a point.
    assert_eq!(numbers(&pkg, "Without a box"), [1.0]);
}

#[test]
fn the_axis_of_a_box_plot_begins_near_the_values() {
    let ends = |samples: &Value| {
        let (pkg, _) = done(&boxes(samples));
        let chart = text(&pkg, "/ppt/charts/chart1.xml");
        let find = |tag: &str| -> f64 {
            let from = chart.find(tag).unwrap() + tag.len();
            chart[from..].split('"').next().unwrap().parse().unwrap()
        };
        (find("<c:min val=\""), find("<c:max val=\""))
    };
    assert_eq!(
        ends(&json!([[97, 98, 99, 101, 104], [98, 99, 100, 100, 101]])),
        (96.0, 104.0)
    );
    assert_eq!(ends(&json!([[2, 4, 6, 8, 11], [1, 5, 6, 7, 8]])).0, 0.0);
    assert_eq!(ends(&json!([[-2, -4, -6, -8, -11], [-5]])).1, 0.0);
}

#[test]
fn what_a_box_plot_cannot_do_is_said() {
    let (_, w) = done(&boxes(&json!([[1, 2, 3], []])));
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w[0].message.contains("only 3 values"));
    let mut many: Vec<f64> = [1.0, 1.1, 1.2, 1.3, 1.4].repeat(20);
    many.extend((0..20).map(|i| 10.0 + f64::from(i)));
    let (pkg, w) = done(&boxes(&json!([many, [1, 2, 3, 4, 5]])));
    assert!(w[0].message.contains("20 values beyond"), "{w:?}");
    assert_eq!(numbers(&pkg, "Beyond 12"), [18.0]);
    for bad in [
        json!({"kind": "box_plot", "series": [{"values": [1, 2]}]}),
        json!({"kind": "box_plot", "series": [{"samples": [[], [null]]}]}),
        json!({"kind": "box_plot", "series": [{"samples": [[1]]}, {"samples": [[1]]}]}),
        json!({"kind": "box_plot", "series": [{"samples": [[1e200]]}]}),
        json!({"kind": "column", "series": [{"values": [1]}, {"name": "b"}]}),
    ] {
        assert!(run(&bad).is_err(), "{bad}");
    }
    let (_, w) = done(
        &json!({"kind": "box_plot", "alt": "x", "labels": true, "legend": "top",
        "series": [{"samples": [[1, 2, 3, 4, 5]], "values": [1]}]}),
    );
    assert_eq!(w.len(), 3, "{w:?}");
}

#[test]
fn a_box_plot_describes_itself() {
    let (pkg, _) = done(&json!({"kind": "box_plot", "categories": ["North"],
        "series": [{"samples": [[1.5, 2, 3, 4, 5]]}]}));
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(slide.contains("box plot: North: median 3,0, half from 1,8 to 4,5"));
}
