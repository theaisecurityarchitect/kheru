//! Icons: as elements, on cards, figures and steps.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};

fn make(slide: &str) -> (String, Vec<Problem>) {
    let json = format!(r#"{{"kheru": 1, "slides": [{slide}]}}"#);
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    (text(&pkg, "/ppt/slides/slide1.xml"), out.warnings)
}

fn elements(elements: &str) -> (String, Vec<Problem>) {
    make(&format!(
        r#"{{"layout": "title_only", "title": "T", "elements": [{elements}]}}"#
    ))
}

#[test]
fn an_icon_is_one_shape_of_lines() {
    let (xml, warnings) = elements(
        r#"{"type": "icon", "icon": "shield-check", "x": 100, "y": 200, "width": 96, "name": "Safe"}"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(xml.matches("<a:custGeom>").count(), 1);
    assert!(xml.contains(r#"name="Safe""#));
    // Twelve eights: a line of 8 points with round ends, and no fill.
    assert!(xml.contains(r#"<a:ln w="101600" cap="rnd">"#), "{xml}");
    assert!(xml.contains(r#"<a:ext cx="1219200" cy="1219200"/>"#));
    // Nothing is said about it, so it is decoration.
    assert!(xml.contains("decorative"));
}

#[test]
fn an_icon_with_a_meaning_says_it() {
    let (xml, _) = elements(
        r#"{"type": "icon", "icon": "lock", "background": "accent1", "x": 100, "y": 200, "alt": "Locked"}"#,
    );
    assert!(xml.contains(r#"descr="Locked""#));
    assert!(xml.contains(r#"prst="ellipse""#));
}

#[test]
fn a_line_joins_icons_with_a_background() {
    let (xml, warnings) = elements(
        r#"{"type": "icon", "icon": "server", "background": "text", "x": 100, "y": 200, "name": "A"},
           {"type": "icon", "icon": "database", "background": "text", "x": 400, "y": 200, "name": "B"},
           {"type": "line", "from": "A", "to": "B"}"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(xml.contains("<a:stCxn") && xml.contains("<a:endCxn"));
}

#[test]
fn unknown_names_are_errors_with_a_hint() {
    let json = r#"{"kheru": 1, "slides": [{"title": "T", "content":
        [{"type": "icon", "icon": "sheild"}, {"type": "icon", "icon": 4}, {"type": "icon"}]}]}"#;
    let problems = check(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_err()
        .problems;
    let said = format!("{problems:?}");
    assert!(
        said.contains("there is no icon") && said.contains("shield"),
        "{said}"
    );
    assert!(said.contains("the name of an icon"), "{said}");
    assert_eq!(problems.len(), 3, "{said}");
}

#[test]
fn an_icon_nobody_sees_is_reported() {
    let (_, warnings) =
        elements(r##"{"type": "icon", "icon": "cloud", "color": "#fefefe", "x": 100, "y": 200}"##);
    assert!(
        warnings
            .iter()
            .any(|w| w.message.contains("the icon has a contrast")),
        "{warnings:?}"
    );
}

#[test]
fn cards_figures_and_steps_take_icons() {
    for (kind, item) in [
        ("cards", r#"{"icon": "leaf", "title": "Green"}"#),
        (
            "numbers",
            r#"{"icon": "euro", "value": "4 M€", "label": "Revenue"}"#,
        ),
        (
            "timeline",
            r#"{"icon": "rocket", "when": "Q1", "title": "Start", "state": "done"}"#,
        ),
    ] {
        let (xml, warnings) = make(&format!(
            r#"{{"title": "T", "build": "fade", "content": [{{"type": "{kind}", "items": [{item}, {item}]}}]}}"#
        ));
        assert!(warnings.is_empty(), "{kind}: {warnings:?}");
        assert_eq!(xml.matches("<a:custGeom>").count(), 2, "{kind}");
    }
}
