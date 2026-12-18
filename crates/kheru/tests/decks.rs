//! Renders whole presentations and looks at the files that come out.

use kheru::{Assets, Limits, render};
use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::xml::Element;

const EXAMPLES: &[(&str, &str, usize)] = &[
    ("pitch", include_str!("../../../examples/pitch.json"), 11),
    (
        "project-status",
        include_str!("../../../examples/project-status.json"),
        8,
    ),
    (
        "business-figures",
        include_str!("../../../examples/business-figures.json"),
        11,
    ),
];

fn make(json: &str) -> kheru::Output {
    match render(json.as_bytes(), &Assets::new(), &Limits::default()) {
        Ok(out) => out,
        Err(f) => panic!("{f}"),
    }
}

fn problems(json: &str) -> Vec<kheru::Problem> {
    render(json.as_bytes(), &Assets::new(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

/// Every relationship id an element or its children refer to.
fn rel_ids(el: &Element, out: &mut Vec<String>) {
    for name in ["id", "embed", "link"] {
        if let Some(v) = el.attr_ns(kheru_ooxml::ns::R, name)
            && !v.is_empty()
        {
            out.push(v.to_owned());
        }
    }
    for child in el.elements() {
        rel_ids(child, out);
    }
}

/// Reads a file back and checks that it holds together: every part is
/// well-formed, every relationship leads somewhere, and every reference in
/// the XML has its relationship.
fn sound(pptx: &[u8]) -> Package {
    let limits = kheru_ooxml::Limits::default();
    let pkg = Package::read(pptx, &limits).expect("the file is a package");
    let names: Vec<String> = pkg.names().map(str::to_owned).collect();
    for source in names.iter().map(String::as_str).chain([ROOT]) {
        if let Some(rels) = pkg.rels(source) {
            for rel in rels.iter().filter(|r| !r.external) {
                let target = pkg.target(source, &rel.id).expect("a target");
                assert!(
                    pkg.contains(&target),
                    "{source} points to {target}, which is missing"
                );
            }
        }
        if source.ends_with(".xml") {
            let root = pkg
                .xml(source, &limits)
                .unwrap_or_else(|e| panic!("{source}: {e}"));
            let mut ids = Vec::new();
            rel_ids(&root, &mut ids);
            for id in ids {
                let known = pkg.rels(source).is_some_and(|r| r.get(&id).is_some());
                assert!(
                    known,
                    "{source} uses the relationship {id}, which it does not have"
                );
            }
        }
    }
    pkg
}

#[test]
fn the_examples_render_without_warnings() {
    for (name, json, slides) in EXAMPLES {
        let out = make(json);
        assert_eq!(out.warnings, Vec::new(), "{name}");
        assert_eq!(out.slides, *slides, "{name}");
        let pkg = sound(&out.pptx);
        let count = pkg
            .names()
            .filter(|n| n.starts_with("/ppt/slides/slide"))
            .count();
        assert_eq!(count, *slides, "{name}");
    }
}

#[test]
fn the_gallery_renders_without_warnings() {
    let mut assets = Assets::new();
    assets.insert(
        "hills.png".into(),
        include_bytes!("../../../examples/hills.png").to_vec(),
    );
    let json = include_str!("../../../examples/gallery.json");
    let out =
        render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    // One picture, used five times.
    assert_eq!(
        pkg.names().filter(|n| n.starts_with("/ppt/media/")).count(),
        1
    );
    let pictures =
        String::from_utf8(pkg.get("/ppt/slides/slide4.xml").unwrap().data.clone()).unwrap();
    assert!(pictures.contains(r#"<a:alphaModFix amt="40000"/>"#));
    assert!(pictures.contains(r#"prst="ellipse""#));
    // Merged cells keep the grid whole: every row has five cells.
    let table = String::from_utf8(pkg.get("/ppt/slides/slide6.xml").unwrap().data.clone()).unwrap();
    assert_eq!(table.matches("<a:tr ").count(), 5);
    assert_eq!(
        table.matches("<a:tc>").count() + table.matches("<a:tc ").count(),
        25
    );
    assert!(
        table.contains(r#"gridSpan="2""#)
            && table.contains(r#"rowSpan="2""#)
            && table.contains(r#"vMerge="1""#)
    );
}

#[test]
fn charts_carry_their_data_as_a_workbook() {
    let out = make(EXAMPLES[2].1);
    let pkg = sound(&out.pptx);
    let charts: Vec<&str> = pkg
        .names()
        .filter(|n| n.starts_with("/ppt/charts/chart"))
        .collect();
    assert_eq!(charts.len(), 5);
    for chart in charts {
        let books = pkg.targets_by_type(chart, kheru_ooxml::ns::rel::PACKAGE);
        assert_eq!(books.len(), 1, "{chart}");
        let book = pkg.get(&books[0]).expect("the workbook");
        // The workbook is a package of its own.
        let inner = Package::read(&book.data, &kheru_ooxml::Limits::default()).expect("a workbook");
        assert!(inner.contains("/xl/workbook.xml"));
    }
}

#[test]
fn the_same_input_gives_the_same_file() {
    for (name, json, _) in EXAMPLES {
        assert_eq!(make(json).pptx, make(json).pptx, "{name}");
    }
}

#[test]
fn notes_sections_and_hidden_slides_are_written() {
    let out = make(
        r##"{"kheru": 1, "slides": [
            {"title": "One", "notes": "Say hello.", "section": "Start"},
            {"title": "Two", "hidden": true, "transition": "fade", "bullets": ["a", ["b ", {"type": "strong", "text": "c"}]]},
            {"title": "Three", "section": "End", "content": [{"type": "paragraph", "text": [{"type": "link", "to": "#1", "text": "back"}, " or ", {"type": "link", "to": "https://example.com", "text": "out"}]}]}
        ]}"##,
    );
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let limits = kheru_ooxml::Limits::default();
    assert!(pkg.contains("/ppt/notesSlides/notesSlide1.xml"));
    assert!(pkg.contains("/ppt/notesMasters/notesMaster1.xml"));
    assert!(!pkg.contains("/ppt/notesSlides/notesSlide2.xml"));
    let two = String::from_utf8(pkg.get("/ppt/slides/slide2.xml").unwrap().data.clone()).unwrap();
    assert!(two.contains(r#"show="0""#));
    assert!(two.contains("<p:fade/>"));
    // "b " and the strong "c" are one paragraph: title, two bullets and
    // the slide number make four.
    assert_eq!(
        two.matches("<a:p>").count() + two.matches("<a:p ").count(),
        4,
        "{two}"
    );
    let pres = String::from_utf8(pkg.get("/ppt/presentation.xml").unwrap().data.clone()).unwrap();
    assert!(
        pres.contains(r#"<p14:section name="Start""#)
            && pres.contains(r#"<p14:section name="End""#)
    );
    let three = pkg.rels("/ppt/slides/slide3.xml").unwrap();
    assert!(
        three
            .iter()
            .any(|r| r.external && r.target == "https://example.com")
    );
    assert!(
        three
            .iter()
            .any(|r| !r.external && r.target.ends_with("slide1.xml"))
    );
    pkg.xml("/ppt/slides/slide3.xml", &limits).unwrap();
}

#[test]
fn pictures_are_embedded_once() {
    let png = kheru_ooxml::image::solid_png(4, 3, [200, 30, 30, 255]);
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png);
    let json = r#"{"kheru": 1, "slides": [
        {"title": "A", "layout": "picture", "picture": {"src": "logo.png", "alt": "A red field"}, "bullets": ["x"]},
        {"title": "B", "content": {"type": "picture", "src": "logo.png", "alt": ""}}
    ]}"#;
    let out =
        render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    assert_eq!(
        pkg.names().filter(|n| n.starts_with("/ppt/media/")).count(),
        1
    );

    let missing = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap_err();
    assert_eq!(missing.problems[0].path, "/slides/0/picture/src");
}

#[test]
fn mistakes_are_reported_with_their_place() {
    let p = problems(r#"{"kheru": 1, "slides": [{"titel": "x"}]}"#);
    assert_eq!(p[0].path, "/slides/0/titel");
    assert_eq!(p[0].hint.as_deref(), Some("did you mean \"title\"?"));

    let p = problems(r#"{"kheru": 2, "slides": []}"#);
    assert_eq!(p[0].path, "/kheru");
    let p = problems(r#"{"slides": []}"#);
    assert_eq!(p[0].path, "/kheru");
    let p = problems(r#"{"kheru": 1, "slides": []}"#);
    assert_eq!(p[0].path, "/slides");
    assert!(!problems("[1, 2").is_empty());
    assert!(!problems("7").is_empty());

    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "x", "chart": {"kind": "pie", "series": [{"values": [1], "axis": "secondary"}]}},
            {"title": "y", "content": {"type": "picture", "src": "../../etc/passwd"}}]}"#,
    );
    assert!(
        p.iter().any(|p| p.path == "/slides/0/chart/series/0/axis"),
        "{p:?}"
    );
    assert!(p.iter().any(|p| p.path == "/slides/1/content/src"), "{p:?}");
}

#[test]
fn shortcuts_are_named_as_the_author_wrote_them() {
    let p = problems(
        r##"{"kheru": 1, "slides": [{"title": "x", "content": "Some text",
            "bullets": ["fine", ["see ", {"type": "link", "to": "#99", "text": "there"}]],
            "chart": {"kind": "pie", "series": [{"values": [1], "axis": "secondary"}]}}]}"##,
    );
    let paths: Vec<&str> = p.iter().map(|p| p.path.as_str()).collect();
    assert!(
        paths.contains(&"/slides/0/chart/series/0/axis"),
        "{paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.starts_with("/slides/0/bullets/1")),
        "{paths:?}"
    );
}

#[test]
fn what_is_hard_to_read_is_pointed_out() {
    let out = make(
        r##"{"kheru": 1, "slides": [{"layout": "title_only", "title": "x", "elements": [
            {"type": "text", "x": 40, "y": 150, "width": 300, "height": 40, "content": "pale", "color": "#f4f4f4"},
            {"type": "text", "x": 40, "y": 220, "width": 300, "height": 40, "content": "tiny", "size": 6},
            {"type": "text", "x": 900, "y": 300, "width": 300, "height": 40, "content": "outside"},
            {"type": "text", "x": 500, "y": 400, "width": 300, "height": 40, "content": "one"},
            {"type": "text", "x": 520, "y": 410, "width": 300, "height": 40, "content": "two"}
        ]}]}"##,
    );
    let has = |path: &str, word: &str| {
        out.warnings
            .iter()
            .any(|w| w.path == path && w.message.contains(word))
    };
    assert!(
        has("/slides/0/elements/0", "contrast"),
        "{:?}",
        out.warnings
    );
    assert!(
        has("/slides/0/elements/1", "hard to read"),
        "{:?}",
        out.warnings
    );
    assert!(
        has("/slides/0/elements/2", "beyond the slide"),
        "{:?}",
        out.warnings
    );
    assert!(
        has("/slides/0/elements/4", "on top of"),
        "{:?}",
        out.warnings
    );
    assert_eq!(out.warnings.len(), 4, "{:?}", out.warnings);
}

#[test]
fn limits_hold() {
    let assets = Assets::new();
    let slide = r#"{"title": "x"}"#;
    let deck = |n: usize| {
        format!(
            r#"{{"kheru": 1, "slides": [{}]}}"#,
            vec![slide; n].join(",")
        )
    };

    let limits = Limits {
        max_slides: 3,
        ..Limits::default()
    };
    assert!(render(deck(3).as_bytes(), &assets, &limits).is_ok());
    assert_eq!(
        render(deck(4).as_bytes(), &assets, &limits)
            .unwrap_err()
            .problems[0]
            .path,
        "/slides"
    );

    let json = deck(1);
    let limits = Limits {
        max_input_bytes: json.len(),
        ..Limits::default()
    };
    assert!(render(json.as_bytes(), &assets, &limits).is_ok());
    let limits = Limits {
        max_input_bytes: json.len() - 1,
        ..Limits::default()
    };
    assert!(render(json.as_bytes(), &assets, &limits).is_err());

    // Nesting: lists in lists.
    let mut nested = String::from(r#""deep""#);
    for _ in 0..40 {
        nested = format!(r#"{{"type": "list", "items": [{nested}]}}"#);
    }
    let json = format!(r#"{{"kheru": 1, "slides": [{{"title": "x", "content": {nested}}}]}}"#);
    let err = render(json.as_bytes(), &assets, &Limits::default()).unwrap_err();
    assert!(err.problems[0].message.contains("nested"), "{err}");

    // A table at and beyond its limits.
    let table = |rows: usize| {
        let row = r#"["a", "b"]"#;
        format!(
            r#"{{"kheru": 1, "fit": "grow", "slides": [{{"title": "x", "table": {{"rows": [{}]}}}}]}}"#,
            vec![row; rows].join(",")
        )
    };
    let limits = Limits {
        max_table_rows: 5,
        ..Limits::default()
    };
    assert!(render(table(5).as_bytes(), &assets, &limits).is_ok());
    assert!(render(table(6).as_bytes(), &assets, &limits).is_err());

    // A chart at and beyond its limits.
    let chart = |points: usize| {
        format!(
            r#"{{"kheru": 1, "slides": [{{"title": "x", "chart": {{"kind": "line", "series": [{{"name": "s", "values": [{}]}}]}}}}]}}"#,
            vec!["1"; points].join(",")
        )
    };
    let limits = Limits {
        max_chart_points: 10,
        ..Limits::default()
    };
    assert!(render(chart(10).as_bytes(), &assets, &limits).is_ok());
    assert!(render(chart(11).as_bytes(), &assets, &limits).is_err());
}

/// Damaged input must never bring the program down: it renders or it
/// reports, nothing else.
#[test]
fn damaged_input_is_refused_or_rendered() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let fragments: &[&str] = &[
        "null",
        "[]",
        "{}",
        "-1",
        "1e308",
        "\"\"",
        "true",
        "[[[[[[",
        "\"#zzzzzz\"",
        "99999999999",
        "\"\\u0000\"",
        "{\"type\":\"chart\"}",
        "{\"type\":\"table\",\"rows\":[[{\"colspan\":9,\"rowspan\":9}]]}",
        "\"-5cm\"",
        "0",
    ];
    let limits = Limits::default();
    let assets = Assets::new();
    for (_, json, _) in EXAMPLES {
        for _ in 0..150 {
            let mut bytes = json.as_bytes().to_vec();
            for _ in 0..(1 + next() % 3) {
                let at = (next() as usize) % bytes.len();
                match next() % 4 {
                    0 => bytes[at] = (next() % 256) as u8,
                    1 => {
                        bytes.remove(at);
                    }
                    2 => {
                        let piece = fragments[(next() as usize) % fragments.len()].as_bytes();
                        bytes.splice(at..at, piece.iter().copied());
                    }
                    _ => {
                        // Replace a whole value: from a colon to the next comma.
                        if let Some(colon) = bytes[at..].iter().position(|b| *b == b':') {
                            let start = at + colon + 1;
                            let end = bytes[start..]
                                .iter()
                                .position(|b| *b == b',')
                                .map_or(start, |e| start + e);
                            let piece = fragments[(next() as usize) % fragments.len()].as_bytes();
                            bytes.splice(start..end, piece.iter().copied());
                        }
                    }
                }
            }
            if let Ok(out) = render(&bytes, &assets, &limits) {
                sound(&out.pptx);
            }
        }
    }
}
