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
            {"title": "T", "numbers": [{"value": "1", "label": "one"}, {"value": "2", "label": "two"}], "takeaway": "Sum"},
            {"title": "T", "layout": "comparison", "left_title": "Before", "left": ["L"],
             "right_title": "After", "right": ["R"], "takeaway": "Sum"},
            {"title": "T", "quote": {"text": "Words", "by": "Somebody"}},
            {"title": "T", "picture": {"src": "hills.png", "alt": "Hills"}, "bullets": ["a"]},
            {"layout": "blank", "title": "T", "content": ["Body"]},
            {"layout": "section", "title": "T", "subtitle": "Sub"}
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

    // In every layout: the title first, what is on the left before what
    // is on the right, the takeaway after the body, footer and number last.
    let in_order = |slide: &str, words: &[&str]| {
        let at: Vec<usize> = words
            .iter()
            .map(|w| {
                slide
                    .find(&format!(">{w}<"))
                    .unwrap_or_else(|| panic!("no {w} in {slide}"))
            })
            .collect();
        assert!(at.windows(2).all(|p| p[0] < p[1]), "{words:?}: {at:?}");
    };
    in_order(
        &slides[3],
        &["T", "Before", "L", "After", "R", "Sum", "Foot"],
    );
    in_order(&slides[4], &["T", "Words", "Somebody", "Foot"]);
    // The picture layout shows no footer.
    in_order(&slides[5], &["T", "a"]);
    assert!(slides[5].find(">a<").unwrap() < slides[5].find("descr=\"Hills\"").unwrap());
    in_order(&slides[6], &["T", "Body"]);
    in_order(&slides[7], &["T", "Sub"]);
    for slide in &slides {
        let names = order(slide);
        assert_eq!(names[0], "Title", "{names:?}");
        if let Some(at) = names.iter().position(|n| n == "Footer") {
            assert!(
                names[at..]
                    .iter()
                    .all(|n| n == "Footer" || n == "Slide Number"),
                "{names:?}"
            );
        }
    }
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
    // The text stands on the bottom of its box, so that a long title grows
    // away from the slide and not into it.
    assert!(title.contains(r#"anchor="b""#), "{title}");
    let long = "A very long title ".repeat(40);
    let (slides, warnings) = make(&format!(
        r#"{{"kheru": 1, "slides": [{{"title": "Start"}}, {{"layout": "blank", "title": "{long}", "content": ["x"]}}]}}"#
    ));
    assert_eq!(warnings, Vec::new());
    let title = slides[1].split("<p:sp>").nth(1).unwrap();
    assert!(
        title.contains(r#"anchor="b""#) && title.contains("<a:off x=\"") && title.contains("y=\"-")
    );

    // A slide without a title is pointed out, whatever its layout.
    let (_, warnings) = make(
        r#"{"kheru": 1, "slides": [{"title": "Start"},
            {"bullets": ["a"]},
            {"layout": "blank", "content": ["a"]},
            {"quote": {"text": "q", "by": "b"}},
            {"layout": "title_only"},
            {"title": "   ", "bullets": ["a"]},
            {"layout": "blank", "title": " ", "content": ["a"]}]}"#,
    );
    let paths: Vec<&str> = warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/slides/1",
            "/slides/2",
            "/slides/3",
            "/slides/4",
            "/slides/5",
            "/slides/6"
        ]
    );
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

    // Spaces are no description. A table and a chart are never decoration;
    // a box or a shape without words is.
    let long = "word ".repeat(500);
    let (slides, warnings) = make(&format!(
        r#"{{"kheru": 1, "slides": [
            {{"title": "T", "picture": {{"src": "hills.png", "alt": "   "}}}},
            {{"title": "T", "table": {{"alt": "", "header": [["A"]], "rows": [["1"]]}}}},
            {{"title": "T", "chart": {{"kind": "column", "alt": " ",
                "categories": ["a"], "series": [{{"name": "Revenue", "values": [1]}}]}}}},
            {{"title": "T", "elements": [
                {{"type": "text", "fill": "accent1", "content": [], "x": 60, "y": 200, "width": 80, "height": 40}},
                {{"type": "shape", "content": [{{"type": "linebreak"}}], "x": 200, "y": 200, "width": 80, "height": 40}},
                {{"type": "shape", "alt": "{long}", "x": 340, "y": 200, "width": 80, "height": 40}}]}}
        ]}}"#
    ));
    assert_eq!(slides[0].matches("adec:decorative").count(), 1);
    assert!(!slides[0].contains("descr="), "{}", slides[0]);
    assert!(!slides[1].contains("adec:decorative") && !slides[1].contains("descr="));
    assert!(!slides[2].contains("adec:decorative") && slides[2].contains("Revenue"));
    assert_eq!(
        slides[3].matches("adec:decorative").count(),
        2,
        "{}",
        slides[3]
    );
    // A description that is too long is cut, and that is said.
    let said: Vec<(&str, &str)> = warnings
        .iter()
        .map(|w| (w.path.as_str(), w.message.as_str()))
        .collect();
    assert_eq!(
        said,
        [(
            "/slides/3/elements/2/alt",
            "the description is longer than 2000 characters and was cut"
        )]
    );
    let kept = slides[3]
        .split("descr=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(kept.chars().count(), 2000);

    // A takeaway that the layout does not show is pointed out.
    let (_, warnings) = make(
        r#"{"kheru": 1, "slides": [{"title": "Start"}, {"layout": "section", "title": "Part", "takeaway": "Lost"}]}"#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].path, "/slides/1/takeaway");
}

/// The pieces of text of a part with the language each one names.
fn spoken(xml: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for tag in ["<a:r>", "<a:fld "] {
        for run in xml.split(tag).skip(1) {
            let end = if tag == "<a:r>" { "</a:r>" } else { "</a:fld>" };
            let run = run.split(end).next().unwrap();
            let Some(text) = run.split("<a:t>").nth(1) else {
                continue;
            };
            let text = text.split("</a:t>").next().unwrap().to_owned();
            let lang = run
                .split("<a:rPr")
                .nth(1)
                .and_then(|p| p.split('>').next())
                .and_then(|p| p.split("lang=\"").nth(1))
                .map(|l| l.split('"').next().unwrap().to_owned());
            out.push((text, lang));
        }
    }
    out
}

#[test]
fn text_says_which_language_it_is_in() {
    let out = render(
        br#"{"kheru": 1, "lang": "de-DE", "footer": {"text": "Fuss", "number": true}, "slides": [
            {"title": "Guten Tag", "notes": "Nur fuer mich",
             "bullets": [["Auf Englisch: ", {"type": "span", "text": "good morning", "lang": "en-GB"}, " und weiter"], "Zweiter Punkt"]},
            {"title": "Tabelle", "table": {"header": [["Kopf", "Zahl"]], "rows": [["Zeile", "1"]]}},
            {"title": "Diagramm", "chart": {"kind": "column", "title": "Umsatz",
                "categories": ["a", "b"], "series": [{"name": "Reihe", "values": [1, 3]}]}},
            {"layout": "blank", "title": "Ohne Titelplatz", "content": ["Inhalt"]}
        ]}"#,
        &assets(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    // Every piece of text on every slide and in the notes names its
    // language: the one of the presentation, or its own.
    let mut pieces = 0;
    for name in pkg.names().filter(|n| {
        n.starts_with("/ppt/slides/slide") || n.starts_with("/ppt/notesSlides/notesSlide")
    }) {
        for (words, lang) in spoken(&text(&pkg, name)) {
            let wanted = if words == "good morning" {
                "en-GB"
            } else {
                "de-DE"
            };
            assert_eq!(lang.as_deref(), Some(wanted), "{name}: {words}");
            pieces += 1;
        }
    }
    assert!(pieces >= 14, "{pieces}");
    let first = text(&pkg, "/ppt/slides/slide1.xml");
    // The paragraph ends in the language of its last piece.
    assert!(first.contains(r#"<a:endParaRPr lang="de-DE"/>"#), "{first}");
    // A chart names its language once, and on its title.
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.contains(r#"<c:lang val="de-DE"/>"#), "{chart}");
    let title = chart
        .split("<c:title>")
        .nth(1)
        .unwrap()
        .split("</c:title>")
        .next()
        .unwrap();
    assert!(title.contains(r#"lang="de-DE""#), "{title}");

    // Without a language nothing is claimed.
    let (slides, _) = make(r#"{"kheru": 1, "slides": [{"title": "T", "bullets": ["a"]}]}"#);
    assert!(!slides[0].contains("lang="), "{}", slides[0]);
}
