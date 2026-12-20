//! Icons in a line of text.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use serde_json::{Value, json};

fn made(element: Value) -> (String, Vec<Problem>) {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "elements": [element]}]});
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{:?}", f.problems));
    let pkg = sound(&out.pptx);
    (text(&pkg, "/ppt/slides/slide1.xml"), out.warnings)
}

fn star() -> Value {
    json!({"type": "icon", "icon": "star"})
}

/// The middle of every icon in points, with how large it is.
fn places(xml: &str) -> Vec<(f64, f64, f64)> {
    let number = |s: &str, key: &str| -> f64 {
        let at = s.find(key).unwrap() + key.len();
        let rest = &s[at..];
        rest[..rest.find('"').unwrap()].parse::<f64>().unwrap() / 12700.0
    };
    xml.split("name=\"Icon in text")
        .skip(1)
        .map(|s| {
            let (x, y) = (number(s, "<a:off x=\""), number(s, "\" y=\""));
            let (w, h) = (number(s, "<a:ext cx=\""), number(s, "\" cy=\""));
            assert!((w - h).abs() < 0.1);
            (x + w / 2.0, y + h / 2.0, w)
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.6
}

fn boxed(content: Value, more: Value) -> Value {
    let mut e = json!({"type": "text", "x": 100, "y": 100, "width": 300, "height": 200, "size": 20,
                       "inset": 0, "content": content});
    e.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    e
}

#[test]
fn an_icon_stands_where_its_gap_is() {
    // At the start of a line: half the gap from the edge.
    let (xml, warnings) = made(boxed(json!([star(), " a"]), json!({})));
    assert!(warnings.is_empty(), "{warnings:?}");
    let [(x, y, side)] = places(&xml)[..] else {
        panic!("{xml}")
    };
    assert!(near(x, 100.0 + 11.6) && side > 18.0 && side < 21.0, "{x}");
    // In the middle of the capital letters of a line 24 points high.
    assert!(near(y, 100.0 + 19.0 - 7.2), "{y}");
    // The same at the right and in the middle, with a space behind it.
    let a = 20.0 * (0.278 + 0.556);
    let of = |align: &str| {
        let (xml, _) = made(boxed(json!([star(), " a"]), json!({"align": align})));
        places(&xml)[0].0
    };
    assert!(near(of("right"), 400.0 - a - 11.6), "{}", of("right"));
    let middle = 250.0 - (23.2 + a) / 2.0 + 11.6;
    assert!(near(of("center"), middle), "{}", of("center"));
    // Every line has the same height in every program.
    assert!(xml.contains("<a:spcPts val=\"2400\"/>"), "{xml}");
    // What holds the place is not seen.
    assert!(xml.contains("<a:noFill/>") && xml.contains("<a:t>\u{B7}</a:t>"));
}

#[test]
fn it_goes_to_the_next_line_with_the_words() {
    let words = "word ".repeat(9);
    let (xml, _) = made(boxed(
        json!([words.clone(), star(), " ", words, star()]),
        json!({}),
    ));
    let all = places(&xml);
    let lines: Vec<i64> = all
        .iter()
        .map(|p| ((p.1 - 100.0) / 24.0).floor() as i64)
        .collect();
    // Six words fill a line of 300 points.
    assert_eq!(lines, [1, 3], "{all:?}");
    for (x, ..) in all {
        assert!((100.0..400.0).contains(&x));
    }
}

#[test]
fn turned_and_in_cells_and_alone() {
    let (xml, _) = made(
        json!({"type": "shape", "x": 100, "y": 100, "width": 200, "height": 100,
                                "rotate": 90, "content": [star()]}),
    );
    // Alone in the middle it stays there, and turns once.
    let [(x, y, _)] = places(&xml)[..] else {
        panic!("{xml}")
    };
    assert!((x - 200.0).abs() < 4.0 && near(y, 150.0), "{x} {y}");
    let icon = &xml[xml.find("name=\"Icon in text").unwrap()..];
    assert!(icon.contains("<a:xfrm rot=\"5400000\">"), "{icon}");

    let (xml, warnings) = made(
        json!({"type": "table", "x": 100, "y": 100, "width": 400, "height": 100, "header": [["A", "B"]],
               "rows": [["Export", {"type": "icon", "icon": "check", "alt": "yes", "align": "center"}]]}),
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let [(x, ..)] = places(&xml)[..] else {
        panic!("{xml}")
    };
    assert!(near(x, 400.0), "{x}");
    assert!(xml.contains("descr=\"yes\""));
}

#[test]
fn it_comes_with_its_paragraph() {
    let item = |w: &str| json!({"type": "paragraph", "text": [w, star()]});
    let (xml, warnings) = made(boxed(
        json!([item("One "), item("Two ")]),
        json!({"animate": {"effect": "fade", "by": "paragraph"}}),
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let timing = &xml[xml.find("<p:timing>").unwrap()..];
    let order: Vec<&str> = timing
        .split("nodeType=\"")
        .skip(1)
        .map(|s| &s[..s.find('"').unwrap()])
        .filter(|n| n.ends_with("Effect"))
        .collect();
    assert_eq!(
        order,
        ["clickEffect", "withEffect", "clickEffect", "withEffect"]
    );
}

#[test]
fn where_a_line_ends_and_an_element_begins() {
    let count = |content: Value| {
        let doc = json!({"kheru": 1, "slides": [{"title": "T", "content": content}]});
        let out = render(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{:?}", f.problems));
        let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
        places(&xml).len()
    };
    assert_eq!(count(json!(["Costs ", star(), " fell"])), 1);
    assert_eq!(count(json!(["Costs fell", star()])), 0);
    assert_eq!(
        count(json!(["Costs ", {"type": "icon", "icon": "star", "width": 80}])),
        0
    );
    // The name may stand under "name" in a line.
    assert_eq!(
        count(json!([{"type": "paragraph", "text": [{"type": "icon", "name": "star"}, " x"]}])),
        1
    );
}

#[test]
fn what_cannot_be_is_said() {
    let (_, warnings) = made(boxed(
        json!(["Wide ", star()]),
        json!({"font": "Comic Sans MS"}),
    ));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].message.contains("estimated"));
    let doc =
        json!({"kheru": 1, "slides": [{"title": "T", "content": "x", "notes": ["a ", star()]}]});
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{:?}", f.problems));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(out.warnings[0].path.starts_with("/slides/0/notes"));
}
