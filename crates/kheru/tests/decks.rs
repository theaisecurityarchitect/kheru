//! Renders whole presentations and looks at the files that come out.

use kheru::{Assets, Limits, render};
mod common;
use common::sound;
use kheru_ooxml::opc::Package;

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
        13,
    ),
    ("regions", include_str!("../../../examples/regions.json"), 7),
    (
        "drawings",
        include_str!("../../../examples/drawings.json"),
        4,
    ),
    ("motion", include_str!("../../../examples/motion.json"), 9),
    (
        "diagrams",
        include_str!("../../../examples/diagrams.json"),
        4,
    ),
    (
        "technical",
        include_str!("../../../examples/technical.json"),
        6,
    ),
    ("icons", include_str!("../../../examples/icons.json"), 7),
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
fn the_examples_with_pictures_render_without_warnings() {
    let mut assets = Assets::new();
    assets.insert(
        "hills.png".into(),
        include_bytes!("../../../examples/hills.png").to_vec(),
    );
    assets.insert(
        "ridge.jpg".into(),
        include_bytes!("../../../examples/ridge.jpg").to_vec(),
    );
    for theme in ["kheru", "midnight", "paper", "slate", "forest", "ember"] {
        let photos = include_str!("../../../examples/photos.json")
            .replace("\"slate\"", &format!("\"{theme}\""));
        let out = render(photos.as_bytes(), &assets, &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
        assert_eq!(out.warnings, Vec::new(), "{theme}");
        sound(&out.pptx);
    }
    let effects = include_str!("../../../examples/effects.json");
    let out =
        render(effects.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    sound(&out.pptx);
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
    assert_eq!(charts.len(), 7);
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

#[test]
fn every_slide_size_gives_a_sound_file_without_warnings() {
    let (_, example, _) = EXAMPLES[1];
    let sizes: &[(&str, i64, i64)] = &[
        (r#""16:9""#, 12_192_000, 6_858_000),
        (r#""4:3""#, 9_144_000, 6_858_000),
        (r#""16:10""#, 9_144_000, 5_715_000),
        (r#""a4""#, 10_692_003, 7_560_056),
        (r#""letter""#, 10_058_400, 7_772_400),
        (r#"{"width": 540, "height": 960}"#, 6_858_000, 12_192_000),
        (
            r#"{"width": "20cm", "height": "20cm"}"#,
            7_200_000,
            7_200_000,
        ),
    ];
    for (size, cx, cy) in sizes {
        let json = example.replacen("{", &format!("{{\"size\": {size},"), 1);
        let out = make(&json);
        assert_eq!(out.warnings, Vec::new(), "{size}");
        let pkg = sound(&out.pptx);
        let xml = common::text(&pkg, "/ppt/presentation.xml");
        assert!(
            xml.contains(&format!("<p:sldSz cx=\"{cx}\" cy=\"{cy}\"")),
            "{size}: {xml}"
        );
        // Nothing is placed outside the slide.
        for n in 1..=8 {
            let slide = common::text(&pkg, &format!("/ppt/slides/slide{n}.xml"));
            for part in slide.split("<a:off x=\"").skip(1) {
                let num = |s: &str| -> i64 { s[..s.find('"').unwrap()].parse().unwrap() };
                let x = num(part);
                let y = num(&part[part.find("y=\"").unwrap() + 3..]);
                let rest = &part[part.find("<a:ext cx=\"").unwrap() + 11..];
                let w = num(rest);
                let h = num(&rest[rest.find("cy=\"").unwrap() + 4..]);
                assert!(
                    x >= 0 && y >= 0 && x + w <= cx + 12_700 && y + h <= cy + 12_700,
                    "{size}, slide {n}: {x},{y} {w}x{h}"
                );
            }
        }
    }
    let wrong = problems(r#"{"kheru": 1, "size": {"width": 10, "height": 500}, "slides": []}"#);
    assert!(wrong.iter().any(|p| p.path == "/size"), "{wrong:?}");
    let wrong = problems(r#"{"kheru": 1, "size": "16:8", "slides": []}"#);
    assert!(wrong.iter().any(|p| p.path == "/size"), "{wrong:?}");
}

#[test]
fn bars_start_at_zero_and_lines_need_not() {
    let chart = |kind: &str, extra: &str| {
        let json = format!(
            r#"{{"kheru": 1, "slides": [{{"title": "x", "chart": {{"kind": "{kind}",
                "series": [{{"name": "s", "values": [420, 400, 390]}}]{extra}}}}}]}}"#
        );
        let pkg = sound(&make(&json).pptx);
        let name = pkg
            .names()
            .find(|n| n.contains("/charts/chart"))
            .unwrap()
            .to_owned();
        common::text(&pkg, &name)
    };
    assert!(chart("column", "").contains(r#"<c:min val="0"/>"#));
    assert!(chart("bar", "").contains(r#"<c:min val="0"/>"#));
    assert!(chart("area", "").contains(r#"<c:min val="0"/>"#));
    assert!(!chart("line", "").contains("<c:min "));
    // The author's own lowest value is kept.
    let own = chart("column", r#", "y_axis": {"min": 300}"#);
    assert!(own.contains(r#"<c:min val="300"/>"#), "{own}");
    // Bars below zero end at zero.
    let json = r#"{"kheru": 1, "slides": [{"title": "x", "chart": {"kind": "column",
        "series": [{"name": "s", "values": [-4, -2]}]}}]}"#;
    let pkg = sound(&make(json).pptx);
    let name = pkg
        .names()
        .find(|n| n.contains("/charts/chart"))
        .unwrap()
        .to_owned();
    assert!(common::text(&pkg, &name).contains(r#"<c:max val="0"/>"#));
    // The author's highest value of zero is kept, not dropped for a lowest of zero.
    let own = chart("column", r#", "y_axis": {"max": 0}"#);
    assert!(
        own.contains(r#"<c:max val="0"/>"#) && !own.contains("<c:min "),
        "{own}"
    );
    // A line on the second axis that dips below zero does not keep the bars from starting at zero.
    let json = r#"{"kheru": 1, "slides": [{"title": "x", "chart": {"kind": "column", "series": [
        {"name": "bars", "values": [420, 400]},
        {"name": "line", "kind": "line", "axis": "secondary", "values": [-1, 2]}]}}]}"#;
    let pkg = sound(&make(json).pptx);
    let name = pkg
        .names()
        .find(|n| n.contains("/charts/chart"))
        .unwrap()
        .to_owned();
    assert_eq!(
        common::text(&pkg, &name)
            .matches(r#"<c:min val="0"/>"#)
            .count(),
        1
    );
}
