//! What a screen reader gets: a title for every slide, the shapes in the
//! order of reading, descriptions, the language, and what is decoration.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, render};

fn assets() -> Assets {
    let mut assets = Assets::new();
    assets.insert(
        "hills.png".into(),
        include_bytes!("../../../examples/hills.png").to_vec(),
    );
    assets
}

fn make(json: &str) -> (Vec<String>, Vec<kheru::Problem>) {
    let out =
        render(json.as_bytes(), &assets(), &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let slides = (1..)
        .map(|n| format!("/ppt/slides/slide{n}.xml"))
        .take_while(|name| pkg.contains(name))
        .map(|name| text(&pkg, &name))
        .collect();
    (slides, out.warnings)
}

/// The names of the shapes of a slide, in the order they are read.
fn order(xml: &str) -> Vec<String> {
    xml.split("<p:cNvPr ")
        .skip(2)
        .filter_map(|rest| {
            let name = rest.split("name=\"").nth(1)?.split('"').next()?;
            // Without the number that makes the name unique.
            Some(
                name.trim_end_matches(|c: char| c.is_ascii_digit())
                    .trim()
                    .to_owned(),
            )
        })
        .collect()
}

#[test]
fn shapes_stand_in_the_order_of_reading() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "footer": {"text": "Foot", "number": true}, "slides": [
            {"title": "T", "left": ["L"], "right": ["R"], "takeaway": "Sum",
             "elements": [{"type": "line", "from": [60, 500], "to": [300, 500]}]},
            {"title": "T", "bullets": ["a"], "takeaway": "Sum"},
            {"title": "T", "numbers": [{"value": "1", "label": "one"}, {"value": "2", "label": "two"}], "takeaway": "Sum"}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    assert_eq!(
        order(&slides[0]),
        [
            "Title",
            "Left",
            "Right",
            "Takeaway",
            "Takeaway text",
            "Line",
            "Footer",
            "Slide Number"
        ]
    );
    assert_eq!(
        order(&slides[1]),
        [
            "Title",
            "Content",
            "Takeaway",
            "Takeaway text",
            "Footer",
            "Slide Number"
        ]
    );
    // The title first, the takeaway after all the figures, the footer last.
    let third = order(&slides[2]);
    assert_eq!(third[0], "Title");
    let at = |name: &str| third.iter().position(|n| n == name).unwrap();
    assert!(third[1..at("Takeaway")].iter().all(|n| n != "Footer"));
    assert_eq!(at("Takeaway text") + 3, third.len());
    let first = slides[2].find(">1<").unwrap();
    assert!(first < slides[2].find(">2<").unwrap() && first < slides[2].find(">Sum<").unwrap());
}

#[test]
fn every_slide_has_a_title_also_where_none_is_shown() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "slides": [
            {"title": "Start"},
            {"layout": "blank", "title": "A picture of hills",
             "elements": [{"type": "picture", "src": "hills.png", "alt": "Hills", "x": 60, "y": 60, "width": 240, "height": 160}]}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    // The title is a title for PowerPoint, comes first, and lies above the slide.
    assert_eq!(order(&slides[1]), ["Title", "Picture"]);
    let title = slides[1].split("<p:sp>").nth(1).unwrap();
    assert!(title.contains(r#"<p:ph type="title"/>"#) && title.contains("A picture of hills"));
    let y: i64 = title
        .split("<a:off ")
        .nth(1)
        .unwrap()
        .split("y=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let height: i64 = title
        .split("<a:ext ")
        .nth(1)
        .unwrap()
        .split("cy=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(y + height < 0, "{y} {height}");

    // A slide without a title is pointed out, whatever its layout.
    let (_, warnings) = make(
        r#"{"kheru": 1, "slides": [{"title": "Start"},
            {"bullets": ["a"]},
            {"layout": "blank", "content": ["a"]},
            {"quote": {"text": "q", "by": "b"}},
            {"layout": "title_only"}]}"#,
    );
    let paths: Vec<&str> = warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(paths, ["/slides/1", "/slides/2", "/slides/3", "/slides/4"]);
    assert!(
        warnings
            .iter()
            .all(|w| w.message == "the slide has no title")
    );
}

#[test]
fn pictures_charts_and_tables_are_described_and_decoration_is_marked() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "slides": [
            {"title": "T", "content": [
                {"type": "picture", "src": "hills.png", "alt": "Green hills under a blue sky", "width": 200},
                {"type": "picture", "src": "hills.png", "alt": "", "width": 200}]},
            {"title": "T", "chart": {"kind": "column", "alt": "Revenue rises from 1 to 3",
                "categories": ["a", "b"], "series": [{"name": "Revenue", "values": [1, 3]}]}},
            {"title": "T", "chart": {"kind": "column",
                "categories": ["a", "b"], "series": [{"name": "Revenue", "values": [1, 3]}]}},
            {"title": "T", "table": {"alt": "Prices by region", "header": [["A", "B"]], "rows": [["1", "2"]]}},
            {"title": "T", "content": [
                {"type": "shape", "shape": "star", "x": 100, "y": 200, "width": 60, "height": 60},
                {"type": "shape", "shape": "arrow_right", "alt": "Leads to the next step", "x": 200, "y": 200, "width": 60, "height": 60},
                {"type": "shape", "shape": "rect", "content": "Words", "x": 300, "y": 200, "width": 90, "height": 60},
                {"type": "line", "from": [100, 320], "to": [400, 320]}]}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    assert!(slides[0].contains(r#"descr="Green hills under a blue sky""#));
    assert_eq!(slides[0].matches("adec:decorative").count(), 1);
    assert!(slides[1].contains(r#"descr="Revenue rises from 1 to 3""#));
    // A chart without a description of its own says at least what it is.
    assert!(
        slides[2].contains("descr=\"") && slides[2].contains("Revenue"),
        "{}",
        slides[2]
    );
    assert!(slides[3].contains(r#"descr="Prices by region""#));
    assert!(slides[3].contains(r#"firstRow="1""#));
    // A shape that says nothing is decoration; one with a description or
    // with text is not.
    let shapes: Vec<&str> = slides[4]
        .split("<p:sp>")
        .skip(2)
        .map(|s| s.split("</p:sp>").next().unwrap())
        .collect();
    assert!(shapes[0].contains("adec:decorative"), "{}", shapes[0]);
    assert!(
        shapes[1].contains(r#"descr="Leads to the next step""#) && !shapes[1].contains("adec:")
    );
    assert!(shapes[2].contains("Words") && !shapes[2].contains("adec:"));
    assert!(
        slides[4]
            .split("<p:cxnSp>")
            .nth(1)
            .unwrap()
            .contains("adec:decorative")
    );

    // What is missing is said.
    let (_, warnings) = make(
        r#"{"kheru": 1, "slides": [
            {"title": "T", "picture": {"src": "hills.png"}},
            {"title": "T", "table": {"rows": [["1", "2"]]}}]}"#,
    );
    let said: Vec<(&str, &str)> = warnings
        .iter()
        .map(|w| (w.path.as_str(), w.message.as_str()))
        .collect();
    assert!(
        said.contains(&("/slides/0/picture", "the picture has no description")),
        "{said:?}"
    );
    assert!(
        said.contains(&("/slides/1/table", "the table has no header row")),
        "{said:?}"
    );
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.message.contains("header row"))
            .count(),
        1
    );
}

#[test]
fn text_says_which_language_it_is_in() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "lang": "de-DE", "slides": [
            {"title": "Guten Tag", "bullets": [["Auf Englisch: ", {"type": "span", "text": "good morning", "lang": "en-GB"}]]}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    assert!(slides[0].contains(r#"lang="de-DE""#) && slides[0].contains(r#"lang="en-GB""#));
    let english = slides[0]
        .split("<a:r>")
        .map(|r| r.split("</a:r>").next().unwrap())
        .find(|r| r.contains("good morning"))
        .unwrap();
    assert!(english.contains(r#"lang="en-GB""#) && !english.contains(r#"lang="de-DE""#));
}
