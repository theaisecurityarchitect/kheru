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

#[test]
fn a_reflection_is_written_with_what_it_needs() {
    let (_, slide, _) = make(&one(r#""kheru""#, r#""reflection": true"#));
    assert!(
        slide.contains(r#"<a:effectLst><a:reflection blurRad="6350" stA="50000" endA="0" endPos="35000" dist="0" dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/></a:effectLst>"#),
        "{slide}"
    );
    let (_, slide, _) = make(&one(
        r#""kheru""#,
        r#""reflection": {"size": 1, "opacity": 0.8, "distance": 10, "blur": 0}, "soft_edge": 2, "shadow": {"blur": 1}"#,
    ));
    let at = |s: &str| slide.find(s).unwrap_or_else(|| panic!("{s} in {slide}"));
    assert!(at("<a:outerShdw") < at("<a:reflection") && at("<a:reflection") < at("<a:softEdge"));
    assert!(slide.contains(r#"stA="80000" endA="0" endPos="100000" dist="127000""#));
    // None of it is none.
    for none in ["false", r#""none""#, r#"{"size": 0}"#] {
        let (_, slide, _) = make(&one(r#""kheru""#, &format!(r#""reflection": {none}"#)));
        assert!(!slide.contains("reflection"), "{none}");
    }
    for (bad, path) in [
        (r#"{"size": 2}"#, "/size"),
        (r#"{"distance": 200}"#, "/distance"),
        ("3", ""),
    ] {
        let p = problems(&one(r#""kheru""#, &format!(r#""reflection": {bad}"#)));
        assert!(p[0].path.ends_with(&format!("/reflection{path}")), "{p:?}");
    }
}

#[test]
fn lines_groups_and_tables_have_effects_of_their_own() {
    let json = r#"{"kheru": 1, "slides": [{"layout": "title_only", "title": "T", "elements": [
        {"type": "line", "from": [60, 400], "to": [300, 360], "shadow": true, "glow": "accent2"},
        {"type": "group", "reflection": true, "soft_edge": 3, "elements": [
            {"type": "shape", "x": 60, "y": 130, "width": 120, "height": 90, "alt": ""}]},
        {"type": "table", "x": 400, "y": 200, "width": 200, "header": [["a"]], "rows": [["b"]], "shadow": {"blur": 4}}]}]}"#;
    let (out, slide, _) = make(json);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let part = |tag: &str| {
        let from = slide.find(&format!("<{tag}>")).expect(tag);
        &slide[from..from + slide[from..].find(&format!("</{tag}>")).unwrap()]
    };
    let line = part("p:cxnSp");
    assert!(line.contains("</a:ln><a:effectLst><a:glow") && line.contains("<a:outerShdw"));
    assert!(part("p:grpSpPr").starts_with("<p:grpSpPr>"));
    let group = part("p:grpSp");
    assert!(
        group.contains("</a:xfrm><a:effectLst><a:reflection"),
        "{group}"
    );
    assert!(group.contains(r#"<a:softEdge rad="38100"/></a:effectLst></p:grpSpPr>"#));
    assert!(slide.contains(r#"<a:tblPr firstRow="1"><a:effectLst><a:outerShdw blurRad="50800""#));
}

#[test]
fn reflections_and_shadows_of_groups_are_drawn() {
    let json = r##"{"kheru": 1, "slides": [{"layout": "blank", "title": "T", "elements": [
        {"type": "shape", "x": 100, "y": 100, "width": 100, "height": 100, "fill": "#FF0000", "alt": "", "reflection": {"size": 1, "opacity": 1, "blur": 0}},
        {"type": "group", "shadow": {"blur": 0, "distance": 40, "angle": 90, "paint": "#0000FF"}, "elements": [
            {"type": "shape", "x": 400, "y": 100, "width": 100, "height": 100, "fill": "#00FF00", "alt": ""},
            {"type": "shape", "x": 450, "y": 100, "width": 100, "height": 100, "fill": "#00FF00", "alt": ""}]}]}]}"##;
    let (out, _, _) = make(json);
    let limits = kheru_view::Limits::default();
    let options = kheru_view::Options {
        width: 960,
        slides: Vec::new(),
    };
    let slides = kheru_view::draw(&out.pptx, &options, &limits).unwrap();
    let at = |x: usize, y: usize| {
        let i = (y * 960 + x) * 4;
        [0, 1, 2].map(|c| slides[0].pixels[i + c])
    };
    assert_eq!(at(150, 150), [255, 0, 0]);
    let [near, far] = [at(150, 205), at(150, 290)];
    assert!(near[0] > 250 && near[1] < 30, "{near:?}");
    assert!(far[1] > 200, "{far:?}");
    // One shadow below both, none of one on the other.
    assert_eq!((at(475, 150), at(475, 220)), ([0, 255, 0], [0, 0, 255]));
    assert_eq!(at(475, 190), [0, 255, 0]);
}
