//! What makes slides good: statements, sources, emphasis, the room that is
//! there, and the advice that goes with them.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, render};
use kheru_ooxml::opc::Package;
use serde_json::{Value, json};

fn made(slides: &Value) -> (Output, Package) {
    let doc = json!({"kheru": 1, "slides": slides});
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    (out, pkg)
}

fn slide(slides: &Value) -> String {
    text(&made(slides).1, "/ppt/slides/slide1.xml")
}

/// The sizes of the letters of a slide, in hundredths of a point.
fn sizes(slide: &str) -> Vec<u32> {
    slide
        .split(" sz=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next()?.parse().ok())
        .collect()
}

/// The advice for a presentation: where, and what it says.
fn advice(doc: Value) -> Vec<(String, String)> {
    let mut doc = doc;
    doc["kheru"] = json!(1);
    render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"))
    .advice
    .into_iter()
    .map(|a| (a.path, a.message))
    .collect()
}

#[test]
fn few_things_become_larger() {
    let of = |n: usize| {
        let items: Vec<Value> = (0..n)
            .map(|i| json!({"value": format!("{i}"), "label": "Plants"}))
            .collect();
        sizes(&slide(
            &json!([{"title": "Where we stand today", "numbers": items}]),
        ))
        .into_iter()
        .max()
        .unwrap()
    };
    assert!(
        of(1) > of(2) && of(2) > of(4),
        "{} {} {}",
        of(1),
        of(2),
        of(4)
    );
}

#[test]
fn a_statement_fills_a_slide() {
    let (out, pkg) = made(&json!([{"layout": "statement",
        "title": "Every second plant already runs without paper", "content": ["And none of them went back."]}]));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let layout = pkg
        .targets_by_type("/ppt/slides/slide1.xml", kheru_ooxml::ns::rel::SLIDE_LAYOUT)
        .remove(0);
    assert!(text(&pkg, &layout).contains(r#"name="Statement""#));
}

#[test]
fn a_source_stands_below_the_content() {
    let xml = slide(
        &json!([{"title": "Revenue grew in every quarter", "source": "Source: annual report 2025",
        "chart": {"kind": "column", "alt": "x", "categories": ["a", "b"], "series": [{"name": "N", "values": [1, 2]}]}}]),
    );
    let shape = xml
        .split("<p:sp>")
        .find(|s| s.contains(r#"name="Source "#))
        .expect("a source");
    assert!(shape.contains("Source: annual report 2025"));
    // It stays out of the way of the chart.
    let top = |s: &str| -> (i64, i64) {
        let y = s
            .split("<a:off ")
            .nth(1)
            .unwrap()
            .split("y=\"")
            .nth(1)
            .unwrap();
        let h = s
            .split("<a:ext ")
            .nth(1)
            .unwrap()
            .split("cy=\"")
            .nth(1)
            .unwrap();
        let n = |s: &str| s.split('"').next().unwrap().parse().unwrap();
        (n(y), n(h))
    };
    let frame = xml.split("<p:graphicFrame>").nth(1).unwrap();
    let frame = frame.replace("<p:xfrm>", "");
    let (y, h) = top(&frame);
    assert!(y + h <= top(shape).0, "{y} {h} {:?}", top(shape));
}

fn chart(more: &Value) -> Value {
    let mut chart = json!({"kind": "line", "alt": "x", "categories": ["2023", "2024", "2025"],
        "series": [{"name": "North", "values": [1, 2, 9]}, {"name": "South", "values": [2, 2, 5]}, {"name": "West", "values": [1, 1, 1]}]});
    for (k, v) in more.as_object().unwrap() {
        chart[k] = v.clone();
    }
    json!([{"title": "The north leads since last year", "chart": chart}])
}

fn chart_xml(more: &Value) -> (Output, String) {
    let (out, pkg) = made(&chart(more));
    let xml = text(&pkg, "/ppt/charts/chart1.xml");
    (out, xml)
}

#[test]
fn lines_that_end_apart_carry_their_names() {
    let (_, xml) = chart_xml(&json!({}));
    assert!(!xml.contains("<c:legend>") && xml.matches(r#"<c:showSerName val="1"/>"#).count() >= 3);
    // Those that end at one place would write their names over each other.
    let close = json!({"series": [{"name": "North", "values": [1, 2, 5]}, {"name": "South", "values": [2, 2, 5]}]});
    assert!(chart_xml(&close).1.contains("<c:legend>"));
    // Whoever wants a legend gets one, and other charts cannot do it.
    assert!(
        chart_xml(&json!({"legend": "top"}))
            .1
            .contains("<c:legend>")
    );
    let (out, xml) = chart_xml(&json!({"kind": "column", "legend": "direct"}));
    assert_eq!(out.warnings[0].path, "/slides/0/chart/legend");
    assert!(xml.contains("<c:legend>"));
}

#[test]
fn what_is_highlighted_keeps_its_colour() {
    let colors = |xml: &str| -> Vec<String> {
        xml.split("<c:ser>")
            .skip(1)
            .map(|s| {
                let p = s.split("<c:spPr>").nth(1).unwrap();
                p[..p.find("</c:spPr>").unwrap()].to_owned()
            })
            .collect()
    };
    let (_, plain) = chart_xml(&json!({"kind": "column"}));
    let (_, xml) = chart_xml(&json!({"kind": "column", "highlight": "South"}));
    let (plain, strong) = (colors(&plain), colors(&xml));
    // The colour it has without it, not that of the first.
    assert!(strong[1].contains("accent2"), "{}", strong[1]);
    assert!(!strong[0].contains("accent") && !strong[2].contains("accent"));
    assert!(plain[2].contains("accent"));
    // One bar of a series.
    let one = json!({"kind": "column", "highlight": ["2024"], "series": [{"name": "N", "values": [1, 2, 3]}]});
    let (_, xml) = chart_xml(&one);
    assert_eq!(xml.matches("<c:dPt>").count(), 3);
    // A name that does not exist is told, with the one that may be meant,
    // and the chart keeps its colours.
    let (out, _) = chart_xml(&json!({"kind": "column", "highlight": "Suoth"}));
    assert_eq!(out.warnings[0].path, "/slides/0/chart/highlight");
    assert!(out.warnings[0].hint.as_deref().unwrap().contains("South"));
}

#[test]
fn numbers_at_the_bars_need_no_axis() {
    let hidden = |more: &Value| {
        let (_, xml) = chart_xml(more);
        let axis = xml.split("<c:valAx>").nth(1).unwrap().to_owned();
        axis.contains(r#"<c:delete val="1"/>"#)
    };
    let one = json!([{"name": "N", "values": [1, 2, 3]}]);
    assert!(hidden(
        &json!({"kind": "column", "labels": true, "series": one})
    ));
    assert!(!hidden(
        &json!({"kind": "column", "labels": false, "series": one})
    ));
    assert!(!hidden(
        &json!({"kind": "column", "labels": true, "series": one, "y_axis": {"title": "EUR"}})
    ));
    // An axis that does not begin at zero has to be seen.
    for said in [
        json!({"min": 0.5}),
        json!({"max": 9}),
        json!({"reversed": true}),
        json!({"hidden": false}),
    ] {
        let more = json!({"kind": "column", "labels": true, "series": one, "y_axis": said});
        assert!(!hidden(&more), "{said}");
    }
    assert!(hidden(
        &json!({"kind": "column", "labels": true, "series": one, "y_axis": {"format": "0.0"}})
    ));
}

#[test]
fn advice_says_what_could_be_better() {
    let long = "This title goes on and on and says so many things at once that nobody who sits in the room will ever read it";
    let points: Vec<String> = (0..9).map(|i| format!("Point number {i}")).collect();
    let found = advice(json!({"slides": [
        {"title": "Our year", "subtitle": "2025"},
        {"title": "Overview", "bullets": points},
        {"title": long, "bullets": ["a"]},
        {"title": long, "bullets": ["b"]},
        {"title": "Revenue grew in all regions of the world", "chart": {"kind": "pie", "alt": "x",
            "categories": ["a","b","c","d","e","f","g","h"], "series": [{"values": [8,7,6,5,4,3,2,1]}]}}
    ]}));
    let has = |path: &str, words: &str| {
        assert!(
            found
                .iter()
                .any(|(p, m)| p.starts_with(path) && m.contains(words)),
            "{path} {words}: {found:#?}"
        );
    };
    has("/slides/1/title", "names a topic");
    has("/slides/2/title", "words");
    has("/slides/3/title", "same");
    has("/slides/1", "9");
    has("/slides/4", "8");
    // The title of the first slide is a name.
    assert!(!found.iter().any(|(p, _)| p == "/slides/0/title"));
}

#[test]
fn good_slides_get_no_advice() {
    let found = advice(json!({"slides": [
        {"title": "Our year", "subtitle": "2025"},
        {"title": "Revenue grew in all regions of the world", "source": "Source: annual report",
         "chart": {"kind": "column", "alt": "x", "categories": ["a", "b"], "series": [{"name": "N", "values": [8, 7]}]}}
    ]}));
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn advice_is_bounded() {
    let slides: Vec<Value> = (0..300)
        .map(|_| json!({"title": "Overview", "bullets": ["a"]}))
        .collect();
    let found = advice(json!({"slides": slides}));
    assert!(found.len() <= 41, "{}", found.len());
}

#[test]
fn a_first_slide_with_drawings_is_no_title_slide() {
    let of = |slide: Value| {
        let (_, pkg) = made(&json!([slide]));
        let layout = pkg
            .targets_by_type("/ppt/slides/slide1.xml", kheru_ooxml::ns::rel::SLIDE_LAYOUT)
            .remove(0);
        text(&pkg, &layout).contains(r#"type="title" preserve="#)
    };
    let drawn = json!([{"type": "shape", "shape": "rect", "alt": "x", "x": 60, "y": 150, "width": 90, "height": 60}]);
    assert!(of(json!({"title": "Ours"})));
    assert!(of(
        json!({"title": "Ours", "subtitle": "2025", "elements": drawn})
    ));
    assert!(!of(json!({"title": "Ours", "elements": drawn})));
}

#[test]
fn an_ordinary_slide_is_checked_completely() {
    let deck = json!([{"title": "T", "elements": (0..20).map(|i| json!({"type": "shape", "shape": "rect",
        "alt": "", "x": 60 + i * 40, "y": 150, "width": 30, "height": 30})).collect::<Vec<_>>()}]);
    let (out, _) = made(&deck);
    assert!(
        !out.warnings
            .iter()
            .any(|w| w.message.contains("holds so much"))
    );
}

#[test]
fn colours_that_were_given_go_with_what_is_highlighted() {
    let colors = ["#FF0000", "#00AA00", "#0000FF"];
    let (_, xml) = chart_xml(&json!({"kind": "column", "colors": colors, "highlight": "West"}));
    assert!(xml.contains("0000FF") && !xml.contains("FF0000"), "{xml}");
    let (_, xml) = chart_xml(
        &json!({"kind": "pie", "colors": colors, "highlight": "2025",
        "series": [{"name": "N", "values": [1, 2, 3]}]}),
    );
    let last = xml.rsplit("<c:dPt>").next().unwrap();
    assert!(last.contains("0000FF"), "{last}");
    assert!(!xml.split("<c:dPt>").skip(1).any(|p| p.contains("FF0000")));
}

#[test]
fn names_at_lines_need_room() {
    let five: Vec<Value> = (6..=10)
        .map(|v| json!({"name": format!("Line {v}"), "values": [1, 2, v]}))
        .collect();
    let on = |height: u32, legend: &str, series: &Value| {
        let mut slides = chart(&json!({"legend": legend, "series": series}));
        let mut c = slides[0]["chart"].take();
        slides[0].as_object_mut().unwrap().remove("chart");
        for (k, v) in [
            ("type", json!("chart")),
            ("x", json!(60)),
            ("y", json!(120)),
            ("width", json!(500)),
            ("height", json!(height)),
        ] {
            c[k] = v;
        }
        slides[0]["elements"] = json!([c]);
        let (out, pkg) = made(&slides);
        (
            out.warnings,
            text(&pkg, "/ppt/charts/chart1.xml").contains("<c:legend>"),
        )
    };
    let five = json!(five);
    assert!(on(100, "auto", &five).1);
    assert!(!on(380, "auto", &five).1);
    assert!(
        on(100, "direct", &five)
            .0
            .iter()
            .any(|w| w.path.ends_with("/legend"))
    );
    // Below zero the axis reaches up to zero.
    let low = json!([{"name": "A", "values": [-1, -10]}, {"name": "B", "values": [-1, -10.3]}, {"name": "C", "values": [-1, -12.5]}]);
    assert!(on(300, "auto", &low).1);
    // A line without values has no end to write at.
    let none = json!([{"name": "A", "values": [1, 2]}, {"name": "B", "values": [null, null]}]);
    let (warnings, _) = on(300, "direct", &none);
    assert!(
        warnings.iter().any(|w| w.path.ends_with("/series/1")),
        "{warnings:?}"
    );
}

#[test]
fn advice_looks_into_groups_and_cards() {
    let pie = json!({"type": "chart", "kind": "pie", "alt": "x", "categories": ["a","b","c","d","e","f","g","h"],
        "series": [{"name": "N", "values": [1,2,3,4,5,6,7,8]}], "x": 100, "y": 150, "width": 400, "height": 300});
    let all = advice(
        json!({"slides": [{"title": "Eight parts make the whole of it",
        "elements": [{"type": "group", "elements": [pie]}]}]}),
    );
    assert!(all.iter().any(|(_, m)| m.contains("slices")), "{all:?}");
    assert!(
        all.iter().any(|(_, m)| m.contains("figures come from")),
        "{all:?}"
    );
    let points: Vec<String> = (0..9).map(|i| format!("P{i}")).collect();
    let all = advice(
        json!({"slides": [{"title": "One card holds all of the points",
        "content": [{"type": "cards", "items": [{"title": "C", "text": [{"type": "list", "items": points}]}]}]}]}),
    );
    assert!(
        all.iter().any(|(p, _)| p.contains("/items/0/text/")),
        "{all:?}"
    );
    let text = |i: usize| json!({"title": format!("This is sentence number {i}"), "content": [{"type": "text", "content": "Words"}, {"type": "line", "from": [100, 400], "to": [500, 400]}]});
    let all = advice(json!({"slides": [text(0), text(1), text(2), text(3)]}));
    assert!(
        all.iter().any(|(_, m)| m.contains("nothing but text")),
        "{all:?}"
    );
}

#[test]
fn a_sign_in_the_format_of_a_waterfall_is_not_doubled() {
    let (_, xml) = chart_xml(
        &json!({"kind": "waterfall", "format": "+0.0", "labels": true,
        "categories": ["A", "B"], "series": [{"name": "N", "values": [10, -3.5]}]}),
    );
    assert!(xml.contains(">+10.0<") && xml.contains(">-3.5<"), "{xml}");
    assert!(!xml.contains("++") && !xml.contains("-+"), "{xml}");
}

#[test]
fn what_stands_below_keeps_off_the_picture() {
    let long =
        "Source: the annual accounts of the company and those of its subsidiaries, not audited";
    let png = kheru_ooxml::image::solid_png(1200, 900, [10, 10, 30, 255]);
    let mut assets = Assets::new();
    assets.insert("p.png".into(), png);
    let doc = json!({"kheru": 1, "slides": [{"title": "The plant runs", "bullets": ["One"],
        "picture": {"src": "p.png", "alt": "A plant"}, "source": long, "takeaway": "It runs well."}]});
    let out = render(doc.to_string().as_bytes(), &assets, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
}

#[test]
fn every_ring_of_a_doughnut_has_labels_that_can_be_read() {
    let values: Vec<f64> = vec![1.0; 120];
    let (out, xml) = chart_xml(&json!({"kind": "doughnut", "labels": true, "alt": "x",
        "series": [{"name": "A", "values": values}, {"name": "B", "values": values}]}));
    assert_eq!(out.warnings, Vec::new());
    assert_eq!(xml.matches("<c:dLbl>").count(), 240);
    let (out, xml) = chart_xml(&json!({"kind": "pie", "labels": true, "alt": "x",
        "series": [{"name": "A", "values": [1, 2]}, {"name": "B", "values": [1, 2]}]}));
    let told = out
        .warnings
        .iter()
        .any(|w| w.message.contains("a pie shows one series"));
    assert!(told, "{:?}", out.warnings);
    assert_eq!(xml.matches("<c:dLbl>").count(), 2);
}

#[test]
fn a_title_the_chart_contradicts_is_told() {
    let deck = |title: &str, more: Value| {
        let chart = json!({"type": "chart", "kind": "column", "categories": ["2024", "2025", "2026"],
            "alt": "Sales", "series": [{"name": "Sales", "values": [4, 5, 6]}]});
        let mut content = vec![chart];
        content.extend(more.as_array().unwrap().iter().cloned());
        advice(
            json!({"kheru": 1, "slides": [{"title": title, "source": "Books", "content": content}]}),
        )
    };
    let said = deck("Sales fall for the third year", json!([]));
    assert!(said.is_empty(), "\"third\" is in doubt: {said:?}");
    let said = deck("Sales fall year by year", json!([]));
    assert!(
        said.len() == 1 && said[0].0 == "/slides/0/title",
        "{said:?}"
    );
    assert!(said[0].1.contains("from 4 to 6"), "{said:?}");
    assert!(deck("Sales grew by 20 % this year", json!([])).is_empty());
    // With two charts nobody knows which one is meant.
    let other = json!([{"type": "chart", "kind": "line", "categories": ["2024", "2025"], "alt": "Costs",
        "series": [{"name": "Costs", "values": [2, 1]}]}]);
    assert!(deck("Sales fall year by year", other).is_empty());
}
