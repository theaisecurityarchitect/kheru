//! Shadows, glows and soft edges, of elements and of the theme.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, Problem, check, render};

fn make(json: &str) -> (Output, String, String) {
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    let theme = text(&pkg, "/ppt/theme/theme1.xml");
    (out, slide, theme)
}

fn problems(json: &str) -> Vec<Problem> {
    check(json.as_bytes(), &Assets::new(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

/// A slide with one shape that has these further fields.
fn one(theme: &str, fields: &str) -> String {
    format!(
        r#"{{"kheru": 1, "theme": {theme}, "slides": [{{"layout": "title_only", "title": "T", "elements": [
        {{"type": "shape", "x": 100, "y": 150, "width": 200, "height": 100, "alt": "A", {fields}}}]}}]}}"#
    )
}

#[test]
fn the_shadow_of_the_theme_is_referred_to() {
    let (_, slide, theme) = make(&one(
        r#"{"base": "kheru", "effects": {"shadow": {"blur": 10, "distance": 4, "angle": 45, "paint": "accent2"}}}"#,
        r#""shadow": true"#,
    ));
    assert!(slide.contains(r#"<a:effectRef idx="3"/>"#), "{slide}");
    assert!(!slide.contains("<a:effectLst"), "{slide}");
    assert!(
        theme.contains(r#"<a:outerShdw blurRad="127000" dist="50800" dir="2700000""#),
        "{theme}"
    );
    assert!(theme.contains(r#"<a:schemeClr val="accent2"/></a:outerShdw>"#));
}

#[test]
fn an_own_shadow_takes_the_rest_from_the_theme() {
    let (_, slide, _) = make(&one(r#""kheru""#, r#""shadow": {"angle": -90}"#));
    assert!(
        slide.contains(r#"<a:outerShdw blurRad="152400" dist="38100" dir="16200000""#),
        "{slide}"
    );
    assert!(!slide.contains("<p:style>"));
    let (_, slide, _) = make(&one(r#""kheru""#, r#""shadow": {"inner": true}"#));
    assert!(slide.contains(r#"<a:innerShdw blurRad="152400" dist="38100" dir="5400000"><"#));
}

#[test]
fn effects_are_written_in_the_order_the_format_asks_for() {
    let (_, slide, _) = make(&one(
        r#""kheru""#,
        r#""soft_edge": 5, "shadow": true, "glow": {"paint": "accent3", "radius": 6}"#,
    ));
    let at = |s: &str| slide.find(s).unwrap_or_else(|| panic!("no {s}"));
    assert!(at(r#"<a:glow rad="76200">"#) < at("<a:outerShdw"));
    assert!(at("<a:outerShdw") < at(r#"<a:softEdge rad="63500"/>"#));
}

#[test]
fn nothing_is_written_where_nothing_is_asked_for() {
    for fields in [
        r#""shadow": false"#,
        r#""shadow": "none""#,
        r#""soft_edge": 0"#,
    ] {
        let (_, slide, _) = make(&one(r#""kheru""#, fields));
        assert!(!slide.contains("<a:effectLst"), "{fields}: {slide}");
        assert!(!slide.contains("<p:style>"), "{fields}: {slide}");
    }
}

#[test]
fn a_theme_without_a_shadow_gives_none() {
    let theme = r#"{"effects": {"shadow": false, "cards": true}}"#;
    let (_, slide, xml) = make(&one(theme, r#""shadow": true"#));
    assert!(
        !slide.contains("Shdw") && !slide.contains("<p:style>"),
        "{slide}"
    );
    assert!(!xml.contains("Shdw"), "{xml}");
}

#[test]
fn cards_cast_a_shadow_when_the_theme_says_so() {
    let deck = |cards: bool| {
        make(&format!(
            r#"{{"kheru": 1, "theme": {{"effects": {{"cards": {cards}}}}}, "slides": [
            {{"title": "T", "numbers": [{{"value": "1", "label": "a"}}, {{"value": "2", "label": "b"}}]}}]}}"#
        ))
        .1
    };
    assert_eq!(deck(true).matches(r#"<a:effectRef idx="3"/>"#).count(), 2);
    assert_eq!(deck(false).matches("effectRef").count(), 0);
}

#[test]
fn mistakes_are_named() {
    for (fields, path) in [
        (r#""shadow": {"blur": 101}"#, "shadow/blur"),
        (r#""shadow": {"distance": -1}"#, "shadow/distance"),
        (r#""shadow": {"angle": 400}"#, "shadow/angle"),
        (r#""shadow": 3"#, "shadow"),
        (r#""glow": {"radius": 1000}"#, "glow/radius"),
        (r#""soft_edge": -2"#, "soft_edge"),
    ] {
        let found = problems(&one(r#""kheru""#, fields));
        assert_eq!(found.len(), 1, "{fields}: {found:?}");
        assert_eq!(found[0].path, format!("/slides/0/elements/0/{path}"));
    }
    let bad = problems(&one(
        r#"{"effects": {"shadow": {"blur": 101}}}"#,
        r#""shadow": true"#,
    ));
    assert_eq!(bad[0].path, "/theme/effects/shadow/blur");
}

#[test]
fn soft_edges_that_leave_nothing_are_pointed_out() {
    let (out, _, _) = make(&one(r#""kheru""#, r#""soft_edge": 60"#));
    assert!(
        out.warnings[0].path.ends_with("/soft_edge"),
        "{:?}",
        out.warnings
    );
}

#[test]
fn a_shadow_of_the_theme_that_falls_inside_stays_inside() {
    let theme = r#"{"base": "kheru", "effects": {"shadow": {"inner": true, "blur": 9}}}"#;
    let (_, slide, _) = make(&one(theme, r#""shadow": {"angle": 10}"#));
    assert!(slide.contains("<a:innerShdw"), "{slide}");
    let (_, slide, _) = make(&one(theme, r#""shadow": {"inner": false}"#));
    assert!(slide.contains("<a:outerShdw"), "{slide}");
}

#[test]
fn no_glow_can_be_said() {
    for none in [r#"false"#, r#""none""#, r#"{"radius": 0}"#] {
        let (_, slide, _) = make(&one(r#""kheru""#, &format!(r#""glow": {none}"#)));
        assert!(!slide.contains("<a:glow"), "{none}: {slide}");
    }
}
