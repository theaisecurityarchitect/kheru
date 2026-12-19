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

#[test]
fn a_background_turns_with_its_icon() {
    let (xml, _) = make(
        r#"{"title": "T", "content": [{"type": "icon", "icon": "star", "background": "accent2", "rotate": 45}]}"#,
    );
    assert_eq!(xml.matches(r#"rot="2700000""#).count(), 2);
    let (xml, warnings) = make(
        r#"{"title": "T", "content": [{"type": "numbers", "rotate": 45, "items": [{"value": "1", "label": "a"}]}]}"#,
    );
    assert!(!xml.contains("rot=") && warnings[0].path.ends_with("/rotate"));
}

#[test]
fn icons_are_looked_at_like_other_elements() {
    let said = |el: &str, what: &str| {
        let (_, warnings) = elements(el);
        let n = warnings.iter().filter(|w| w.message.contains(what)).count();
        assert_eq!(n, 1, "{el}: {warnings:?}");
    };
    said(
        r#"{"type": "icon", "icon": "star", "x": 940, "y": 520}"#,
        "beyond the slide",
    );
    said(
        r#"{"type": "icon", "icon": "star", "x": 940, "y": 520, "background": "accent1", "alt": "A"}"#,
        "beyond the slide",
    );
    said(
        r##"{"type": "icon", "icon": "star", "x": 400, "y": 300, "color": "#aaaaaa", "background": "#ffffff", "alt": "A"}"##,
        "contrast",
    );
    said(
        r#"{"type": "text", "content": "Words that stand here", "x": 400, "y": 300, "width": 300, "height": 60},
           {"type": "icon", "icon": "star", "x": 420, "y": 305, "background": "accent1", "alt": "A"}"#,
        "on top of",
    );
}

#[test]
fn icons_are_seen_on_every_ground() {
    let steps = r#"[{"when": "Q1", "title": "A", "state": "planned", "icon": "star"},
                    {"when": "Q2", "title": "B", "state": "active", "icon": "flag"},
                    {"when": "Q3", "title": "C", "state": "done", "icon": "check"}]"#;
    for theme in ["kheru", "midnight", "ember"] {
        for slide in [
            format!(r#"{{"layout": "section", "title": "T", "elements": [{{"type": "timeline", "items": {steps}, "x": 60, "y": 320, "width": 800, "height": 180}}]}}"#),
            r#"{"layout": "section", "title": "T", "elements": [{"type": "numbers", "cards": false, "items": [{"value": "1", "label": "a", "icon": "star"}], "x": 60, "y": 360, "width": 400, "height": 120}]}"#.to_owned(),
            r#"{"background": "accent1", "content": [{"type": "icon", "icon": "star"}]}"#.to_owned(),
        ] {
            let json = format!(r#"{{"kheru": 1, "theme": "{theme}", "slides": [{slide}]}}"#);
            let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
                .unwrap_or_else(|f| panic!("{f}"));
            let faint: Vec<_> = out.warnings.iter().filter(|w| w.message.contains("icon")).collect();
            assert!(faint.is_empty(), "{theme}: {slide}: {faint:?}");
        }
    }
}

#[test]
fn icons_leave_room_for_the_words() {
    let card = r#"{"icon": "shield", "title": "Secure", "text": "Keys stay in your own vault."}"#;
    let nine = [card; 9].join(",");
    let (_, warnings) = make(&format!(
        r#"{{"title": "T", "content": [{{"type": "cards", "items": [{nine}]}}]}}"#
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let figures = r#"{"value": "4.2 M€", "label": "Revenue", "icon": "chart"},
        {"value": "31", "label": "Customers", "icon": "users"},
        {"value": "12 %", "label": "Growth", "icon": "growth"}"#;
    let (xml, warnings) = make(&format!(
        r#"{{"title": "T", "left": [{{"type": "numbers", "items": [{figures}]}}], "right": ["x"]}}"#
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(xml.contains(r#"sz="2"#), "{xml}");
}
