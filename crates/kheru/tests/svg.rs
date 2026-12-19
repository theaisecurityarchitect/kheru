//! SVG pictures, with and without a bitmap beside them.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, Problem, check, render};

const PLANT: &[u8] = include_bytes!("../../../examples/plant.svg");

fn assets() -> Assets {
    let mut a = Assets::new();
    a.insert("plant.svg".into(), PLANT.to_vec());
    a.insert(
        "plant.png".into(),
        kheru_ooxml::image::solid_png(1600, 1000, [1, 2, 3, 255]),
    );
    a.insert(
        "square.png".into(),
        kheru_ooxml::image::solid_png(800, 800, [1, 2, 3, 255]),
    );
    a.insert(
        "bad.svg".into(),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><script/></svg>"#.to_vec(),
    );
    a
}

fn make(json: &str, assets: &Assets) -> Output {
    render(json.as_bytes(), assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"))
}

fn problems(json: &str) -> Vec<Problem> {
    check(json.as_bytes(), &assets(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

fn picture(fields: &str) -> String {
    format!(
        r#"{{"kheru": 1, "slides": [{{"layout": "title_only", "title": "T", "elements": [
        {{"type": "picture", "name": "P", "alt": "A", "x": 60, "y": 140, "width": 320, "height": 200, {fields}}}]}}]}}"#
    )
}

#[test]
fn an_svg_goes_in_with_its_bitmap() {
    let out = make(
        &picture(r#""src": "plant.svg", "fallback": "plant.png""#),
        &assets(),
    );
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    let target = |marker: &str| {
        let rest = &slide[slide.find(marker).unwrap() + marker.len()..];
        pkg.target("/ppt/slides/slide1.xml", &rest[..rest.find('"').unwrap()])
            .unwrap()
    };
    assert!(target(r#"<a:blip r:embed=""#).ends_with(".png"));
    let svg = target(
        r#"<asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed=""#,
    );
    // The bytes are those that were handed over.
    assert_eq!(pkg.get(&svg).unwrap().data, PLANT);
    assert_eq!(pkg.get(&svg).unwrap().content_type, "image/svg+xml");
}

#[test]
fn an_svg_alone_gets_a_bitmap_drawn() {
    let out = make(&picture(r#""src": "plant.svg""#), &assets());
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(slide.contains("<a:blip r:embed="), "{slide}");
    let png = pkg.names().find(|n| n.ends_with(".png")).unwrap();
    let data = &pkg.get(png).unwrap().data;
    let info = kheru_ooxml::image::sniff(data, 2000, &kheru_ooxml::Limits::default()).unwrap();
    assert_eq!((info.width, info.height), (1600, 1000));
    // What the bitmap shows otherwise is told.
    let mut files = assets();
    files.insert(
        "odd.svg".into(),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><text y="8" font-family="Papyrus">a</text></svg>"#.to_vec(),
    );
    let out = make(&picture(r#""src": "odd.svg""#), &files);
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(out.warnings[0].message.contains("another font"));
    let out = make(
        r#"{"kheru": 1, "slides": [{"title": "T", "background_picture": "plant.svg", "bullets": ["a"]}]}"#,
        &assets(),
    );
    let slide = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    assert!(slide.find("asvg:svgBlip").unwrap() < slide.find("<p:spTree>").unwrap());
    assert!(slide.find("<a:blip r:embed=").unwrap() < slide.find("<p:spTree>").unwrap());
    assert_eq!(out.warnings, Vec::new());
}

#[test]
fn a_fallback_has_to_be_one() {
    for (fields, path) in [
        (r#""src": "bad.svg""#, "src"),
        (r#""src": "plant.svg", "fallback": "plant.svg""#, "fallback"),
        (r#""src": "plant.png", "fallback": "plant.png""#, "fallback"),
        (r#""src": "plant.svg", "fallback": "no.png""#, "fallback"),
    ] {
        let found = problems(&picture(fields));
        assert_eq!(found.len(), 1, "{fields}: {found:?}");
        assert_eq!(found[0].path, format!("/slides/0/elements/0/{path}"));
    }
    let out = make(
        &picture(r#""src": "plant.svg", "fallback": "square.png""#),
        &assets(),
    );
    assert!(out.warnings[0].message.contains("proportions"));
}

#[test]
fn an_svg_takes_the_place_of_a_picture_in_a_file_and_leaves_again() {
    let mut files = assets();
    let first = make(&picture(r#""src": "plant.png""#), &files).pptx;
    files.insert("deck.pptx".into(), first);
    let edit = |picture: &str| {
        format!(
            r#"{{"kheru": 1, "edit": "deck.pptx", "changes": [{{"slide": 1, "pictures": {{"P": {picture}}}}}]}}"#
        )
    };
    let alone = make(&edit(r#"{"src": "plant.svg", "alt": "B"}"#), &files);
    let slide = text(&sound(&alone.pptx), "/ppt/slides/slide1.xml");
    assert!(slide.contains("asvg:svgBlip"), "{slide}");
    assert_eq!(alone.warnings, Vec::new());

    let both = make(
        &edit(r#"{"src": "plant.svg", "fallback": "square.png", "alt": "B"}"#),
        &files,
    );
    let pkg = sound(&both.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(slide.contains("asvg:svgBlip") && slide.contains("<a:blip r:embed="));
    // Back to a bitmap: nothing of the drawing stays behind.
    files.insert("deck.pptx".into(), both.pptx);
    let back = make(&edit(r#"{"src": "plant.png", "alt": "C"}"#), &files);
    let pkg = sound(&back.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(!slide.contains("svgBlip"), "{slide}");
    assert!(!pkg.names().any(|n| n.ends_with(".svg")));
}

/// What is wrong with an SVG that a file brings along matters as much as
/// with one that is handed over.
#[test]
fn an_svg_of_a_file_is_checked_as_well() {
    let first = make(
        &picture(r#""src": "plant.svg", "fallback": "plant.png""#),
        &assets(),
    )
    .pptx;
    let mut pkg = sound(&first);
    let svg = pkg
        .names()
        .find(|n| n.ends_with(".svg"))
        .unwrap()
        .to_owned();
    let bad = assets()["bad.svg"].clone();
    pkg.put(&svg, "image/svg+xml", bad.clone()).unwrap();
    let mut files = assets();
    files.insert("deck.pptx".into(), pkg.write().unwrap());
    let edit = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [{"slide": 1, "title": "New"}]}"#;
    let out = make(edit, &files);
    let after = sound(&out.pptx);
    assert!(!after.contains(&svg));
    let slide = text(&after, "/ppt/slides/slide1.xml");
    assert!(
        !slide.contains("svgBlip") && slide.contains("<a:blip r:embed="),
        "{slide}"
    );
    assert!(
        out.warnings.iter().any(|w| w.message.contains("SVG")),
        "{:?}",
        out.warnings
    );

    // With no bitmap beside it there is nothing to show instead. Nor does
    // another name help.
    let png = sound(&first)
        .names()
        .find(|n| n.ends_with(".png"))
        .unwrap()
        .to_owned();
    pkg.put(&png, "image/png", bad).unwrap();
    files.insert("deck.pptx".into(), pkg.write().unwrap());
    let err = render(edit.as_bytes(), &files, &Limits::default()).unwrap_err();
    assert!(
        err.problems[0].message.contains("cannot be carried over"),
        "{err}"
    );
}

#[test]
fn what_powerpoint_leaves_out_of_an_svg_is_told_once() {
    let mut files = assets();
    files.insert(
        "shadow.svg".into(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 90"><filter id="f"><feDropShadow/></filter><rect width="50" height="50" filter="url(#f)"/></svg>"##.to_vec(),
    );
    for more in ["", r#", "fallback": "square.png""#] {
        let one = format!(
            r#"{{"title": "T", "elements": [{{"type": "picture", "alt": "A", "src": "shadow.svg"{more}}}]}}"#
        );
        let out = make(
            &format!(r#"{{"kheru": 1, "slides": [{one}, {one}]}}"#),
            &files,
        );
        let told = out
            .warnings
            .iter()
            .filter(|w| w.message.contains("feDropShadow"))
            .count();
        assert_eq!(told, 1, "{:?}", out.warnings);
    }
}

/// Cards are tried before they are placed. What is told then must not be lost.
#[test]
fn what_an_svg_in_a_card_lacks_is_told() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><defs><path id="p" d="M0 10H40"/></defs><text font-family="Papyrus" font-size="9"><textPath href="#p">along</textPath></text></svg>"##;
    let files = Assets::from([("a.svg".to_owned(), svg.as_bytes().to_vec())]);
    let card = r#"{"title": "One", "picture": {"src": "a.svg", "alt": "A"}}"#;
    let json = format!(
        r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {{"type": "cards", "items": [{card}, {card}]}}}}]}}"#
    );
    let out = kheru::render(json.as_bytes(), &files, &Default::default()).unwrap();
    let told = |word: &str| {
        let found = out.warnings.iter().filter(|w| w.message.contains(word));
        found.count()
    };
    let all = format!("{:?}", out.warnings);
    assert_eq!((told("vanishes"), told("another font")), (1, 1), "{all}");
}

/// An SVG that takes too long is tried once, not again on each slide.
#[test]
fn an_svg_that_takes_too_long_is_tried_once() {
    let blur = r#"<g filter="url(#f)">"#;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 90"><filter id="f">{}</filter>{}<rect width="90" height="90"/>{}</svg>"##,
        r#"<feGaussianBlur stdDeviation="9"/>"#.repeat(90),
        blur.repeat(9),
        "</g>".repeat(9)
    );
    let files = Assets::from([("a.svg".to_owned(), svg.into_bytes())]);
    let slide = r#"{"title": "T", "content": {"type": "image", "src": "a.svg", "alt": "A"}}"#;
    let json = format!(r#"{{"kheru": 1, "slides": [{}]}}"#, [slide; 8].join(", "));
    let start = std::time::Instant::now();
    let out = kheru::render(json.as_bytes(), &files, &Default::default()).unwrap();
    assert!(start.elapsed().as_secs() < 25, "{:?}", start.elapsed());
    let late = out
        .warnings
        .iter()
        .filter(|w| w.message.contains("in the time"));
    assert_eq!(late.count(), 1, "{:?}", out.warnings);
}
