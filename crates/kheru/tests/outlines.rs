//! Groups sized as a whole, lines at points that handles move, and what is
//! inside an outline that crosses itself.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use serde_json::{Value, json};

fn made(elements: Value) -> (String, Vec<Problem>) {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "elements": elements}]});
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{:?}", f.problems));
    let pkg = sound(&out.pptx);
    (text(&pkg, "/ppt/slides/slide1.xml"), out.warnings)
}

/// The part of the slide from the name of an element on.
fn of<'a>(xml: &'a str, name: &str) -> &'a str {
    &xml[xml.find(&format!("name=\"{name}\"")).expect(name)..]
}

fn number(s: &str, key: &str) -> f64 {
    let rest = &s[s.find(key).expect(key) + key.len()..];
    rest[..rest.find('"').unwrap()].parse().unwrap()
}

/// Left, top, width and height in points.
fn frame(xml: &str, name: &str) -> [f64; 4] {
    let s = of(xml, name);
    ["<a:off x=\"", "\" y=\"", "<a:ext cx=\"", "\" cy=\""].map(|k| {
        let s = &s[s.find("<a:off").unwrap()..];
        (number(s, k) / 1270.0).round() / 10.0
    })
}

fn group(more: Value) -> Value {
    let mut g = json!({"type": "group", "name": "G", "elements": [
        {"type": "shape", "name": "A", "x": 100, "y": 200, "width": 100, "height": 50,
         "stroke": {"paint": "text", "thickness": 2}, "content": "Hi", "size": 14},
        {"type": "shape", "name": "B", "x": 250, "y": 200, "width": 50, "height": 100}]});
    g.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    json!([g])
}

#[test]
fn a_group_is_moved_and_sized_as_a_whole() {
    let (xml, _) = made(group(json!({"x": 50, "width": 400})));
    assert_eq!(frame(&xml, "A"), [50.0, 200.0, 200.0, 100.0]);
    assert_eq!(frame(&xml, "B"), [350.0, 200.0, 100.0, 200.0]);
    let a = of(&xml, "A");
    assert_eq!(number(a, "<a:ln w=\""), 4.0 * 12700.0);
    assert_eq!(number(a, " sz=\""), 2800.0);
    // Both: stretched, and the letters by the smaller of the two.
    let (xml, _) = made(group(json!({"width": 400, "height": 100})));
    assert_eq!(frame(&xml, "A"), [100.0, 200.0, 200.0, 50.0]);
    assert_eq!(number(of(&xml, "A"), " sz=\""), 1400.0);
}

#[test]
fn a_group_cannot_be_sized_to_nothing() {
    for size in [json!(0), json!(-5)] {
        let doc = json!({"kheru": 1, "slides": [{"elements": group(json!({"width": size}))}]});
        let failed = render(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        );
        assert!(failed.is_err());
    }
}

#[test]
fn a_line_goes_where_a_handle_moves_its_point() {
    let deck = |adjust: f64| {
        made(json!([
            {"type": "shape", "shape": "triangle", "name": "T", "adjust": adjust,
             "x": 300, "y": 250, "width": 200, "height": 100},
            {"type": "line", "name": "L", "from": [100, 150], "to": {"shape": "T", "side": "top"}}]))
    };
    for (adjust, width) in [(0.5, 300.0), (0.2, 240.0), (1.0, 400.0)] {
        let (xml, warnings) = deck(adjust);
        assert_eq!(frame(&xml, "L"), [100.0, 150.0, width, 100.0]);
        assert!(of(&xml, "L").contains("<a:endCxn id="));
        assert!(
            !warnings.iter().any(|w| w.message.contains("attached")),
            "{warnings:?}"
        );
    }
}

const STAR: &str = "M50 0 L79 90 L2 35 L98 35 L21 90 Z";

fn paths(more: Value) -> (usize, Vec<Problem>) {
    let mut e = json!({"type": "curve", "name": "C", "path": STAR, "fill": "accent1",
                       "x": 100, "y": 150, "width": 100, "height": 100});
    e.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let (xml, warnings) = made(json!([e]));
    (of(&xml, "C").matches("<a:path ").count(), warnings)
}

#[test]
fn an_outline_is_filled_by_the_rule_asked_for() {
    // What is filled, and the outline as it was drawn.
    assert_eq!(paths(json!({})).0, 2);
    assert_eq!(paths(json!({"fill_rule": "non-zero"})).0, 2);
    assert_eq!(paths(json!({"fill_rule": "even_odd"})).0, 1);
    // Nothing is gone around twice.
    assert_eq!(paths(json!({"path": "M0 0 H10 V10 H0 Z"})).0, 1);
    let long: String = (0..200)
        .map(|i| format!("C{} 9 {} 0 {} 5 ", i % 90, i % 70, i % 100))
        .collect();
    let long = format!("M0 0 {long}Z");
    let (n, warnings) = paths(json!({"path": long, "fill_rule": "non_zero"}));
    assert_eq!(n, 1);
    assert!(warnings.iter().any(|w| w.path.ends_with("/fill_rule")));
    let (_, warnings) = paths(json!({"path": long}));
    assert!(!warnings.iter().any(|w| w.path.ends_with("/fill_rule")));
}

#[test]
fn a_rule_without_a_fill_is_told() {
    let (_, warnings) = made(
        json!([{"type": "curve", "path": STAR, "fill_rule": "even_odd",
        "x": 100, "y": 150, "width": 100, "height": 100}]),
    );
    assert!(warnings.iter().any(|w| w.path.ends_with("/fill_rule")));
}
