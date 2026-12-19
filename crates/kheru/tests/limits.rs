//! Every limit is reached but not crossed, and what an independent review
//! found stays fixed.

mod common;
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};

fn deck(slides: &str) -> String {
    format!(r#"{{"kheru": 1, "slides": [{slides}]}}"#)
}

/// A deck whose text boxes grow instead of shrinking their text.
fn roomy(slides: &str) -> String {
    format!(r#"{{"kheru": 1, "fit": "grow", "slides": [{slides}]}}"#)
}

fn errors(json: &str, assets: &Assets, limits: &Limits) -> Vec<Problem> {
    render(json.as_bytes(), assets, limits)
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

/// Renders at the limit, fails beyond it, and says what was too much.
fn edge(fine: &str, too_much: &str, assets: &Assets, limits: &Limits, word: &str) {
    if let Err(f) = render(fine.as_bytes(), assets, limits) {
        panic!("at the limit ({word}): {f}");
    }
    let found = errors(too_much, assets, limits);
    assert!(
        found.iter().any(|p| p.message.contains(word)),
        "beyond the limit ({word}): {found:?}"
    );
    // Checking says the same as rendering.
    assert!(check(too_much.as_bytes(), assets, limits).is_err());
}

fn png(n: u8) -> Vec<u8> {
    kheru_ooxml::image::solid_png(4, 3, [n, 30, 30, 255])
}

#[test]
fn values_elements_and_shapes_are_limited() {
    let none = Assets::new();
    let list = |n: usize| {
        deck(&format!(
            r#"{{"title": "x", "bullets": [{}]}}"#,
            vec!["1"; n].join(",")
        ))
    };
    // The deck has two values besides the items of the list.
    let limits = Limits {
        max_values: 12,
        ..Limits::default()
    };
    edge(&list(10), &list(11), &none, &limits, "values");
    // Commas inside text are not values.
    let wordy = deck(r#"{"title": "a, b, c, d, e, f, g, h, i, j, k, l, m \" , , ,"}"#);
    assert!(render(wordy.as_bytes(), &none, &limits).is_ok());

    let shapes = |n: usize| {
        let one =
            r#"{"type": "shape", "shape": "rect", "x": 10, "y": 10, "width": 5, "height": 5}"#;
        deck(&format!(
            r#"{{"layout": "blank", "elements": [{}]}}"#,
            vec![one; n].join(",")
        ))
    };
    let limits = Limits {
        max_elements: 6,
        ..Limits::default()
    };
    edge(&shapes(6), &shapes(7), &none, &limits, "elements");
    let limits = Limits {
        max_shapes_per_slide: 6,
        ..Limits::default()
    };
    edge(&shapes(6), &shapes(7), &none, &limits, "shapes");
}

#[test]
fn text_is_limited() {
    let none = Assets::new();
    let line = |n: usize| {
        deck(&format!(
            r#"{{"layout": "blank", "content": "{}"}}"#,
            "a".repeat(n)
        ))
    };
    let limits = Limits {
        max_text_bytes: 50,
        ..Limits::default()
    };
    edge(&line(50), &line(51), &none, &limits, "bytes");

    let paragraphs = |n: usize| {
        roomy(&format!(
            r#"{{"layout": "blank", "content": [{}]}}"#,
            vec![r#""a""#; n].join(",")
        ))
    };
    let limits = Limits {
        max_paragraphs: 8,
        ..Limits::default()
    };
    edge(&paragraphs(8), &paragraphs(9), &none, &limits, "paragraphs");

    let runs = |n: usize| {
        deck(&format!(
            r#"{{"layout": "blank", "content": [["a", {}]]}}"#,
            vec![r#"{"type": "strong", "text": "b"}"#; n].join(",")
        ))
    };
    let limits = Limits {
        max_runs: 8,
        ..Limits::default()
    };
    edge(&runs(7), &runs(8), &none, &limits, "formatted text");
}

#[test]
fn pictures_are_limited() {
    let mut assets = Assets::new();
    for n in 0..4u8 {
        assets.insert(format!("p{n}.png"), png(n));
    }
    let pictures = |n: usize| {
        let all: Vec<String> = (0..n)
            .map(|i| format!(r#"{{"type": "picture", "src": "p{i}.png", "alt": ""}}"#))
            .collect();
        deck(&format!(
            r#"{{"title": "x", "content": {{"type": "columns", "columns": [{}]}}}}"#,
            all.join(",")
        ))
    };
    let limits = Limits {
        max_pictures: 3,
        ..Limits::default()
    };
    edge(
        &pictures(3),
        &pictures(4),
        &assets,
        &limits,
        "different pictures",
    );

    let size = png(0).len() as u64;
    let limits = Limits {
        max_picture_bytes: size,
        ..Limits::default()
    };
    assert!(render(pictures(1).as_bytes(), &assets, &limits).is_ok());
    let limits = Limits {
        max_picture_bytes: size - 1,
        ..Limits::default()
    };
    assert!(
        errors(&pictures(1), &assets, &limits)[0]
            .message
            .contains("at most")
    );

    let all: u64 = (0..3u8).map(|n| png(n).len() as u64).sum();
    let limits = Limits {
        max_media_bytes: all,
        ..Limits::default()
    };
    edge(&pictures(3), &pictures(4), &assets, &limits, "together");

    let limits = Limits {
        max_picture_side: 4,
        ..Limits::default()
    };
    assert!(render(pictures(1).as_bytes(), &assets, &limits).is_ok());
    let limits = Limits {
        max_picture_side: 3,
        ..Limits::default()
    };
    assert!(render(pictures(1).as_bytes(), &assets, &limits).is_err());

    // A limit as large as a number can be is no reason to stumble.
    let limits = Limits {
        max_picture_bytes: u64::MAX,
        max_media_bytes: u64::MAX,
        max_elements: usize::MAX,
        ..Limits::default()
    };
    let inline = deck(
        r#"{"title": "x", "content": {"type": "picture", "src": "data:image/png;base64,AAAA", "alt": ""}}"#,
    );
    assert!(render(inline.as_bytes(), &assets, &limits).is_err());
    assert!(render(pictures(2).as_bytes(), &assets, &limits).is_ok());
}

#[test]
fn a_picture_that_fails_is_counted_once_and_always_reported() {
    // The size of a picture is asked for before it is placed; neither that
    // nor a trial layout may swallow the problem or count the bytes twice.
    let mut assets = Assets::new();
    assets.insert("ok.png".into(), png(1));
    let cards = deck(
        r#"{"title": "x", "content": {"type": "cards", "items": [{"title": "A", "picture": {"src": "missing.png", "alt": ""}}]}}"#,
    );
    let found = errors(&cards, &assets, &Limits::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].path.ends_with("/picture/src"), "{found:?}");
    assert!(found[0].message.contains("missing.png"));

    let twice = deck(
        r#"{"title": "A", "layout": "picture", "picture": {"src": "ok.png", "alt": ""}, "bullets": ["x"]},
           {"title": "B", "content": {"type": "cards", "items": [{"title": "A", "picture": {"src": "ok.png", "alt": ""}}]}}"#,
    );
    let limits = Limits {
        max_media_bytes: png(1).len() as u64,
        ..Limits::default()
    };
    assert!(render(twice.as_bytes(), &assets, &limits).is_ok());
}

#[test]
fn tables_are_limited_and_merged_cells_must_not_collide() {
    let none = Assets::new();
    let table = |columns: usize| {
        roomy(&format!(
            r#"{{"title": "x", "table": {{"rows": [[{}]]}}}}"#,
            vec![r#""a""#; columns].join(",")
        ))
    };
    let limits = Limits {
        max_table_columns: 4,
        ..Limits::default()
    };
    assert!(render(table(4).as_bytes(), &none, &limits).is_ok());
    assert!(render(table(5).as_bytes(), &none, &limits).is_err());

    let collide = deck(
        r#"{"title": "x", "table": {"columns": 3, "rows": [
            ["a", {"type": "cell", "content": "b", "rowspan": 2}, "c"],
            [{"type": "cell", "content": "d", "colspan": 3}]]}}"#,
    );
    let found = errors(&collide, &none, &Limits::default());
    assert_eq!(found[0].path, "/slides/0/table/rows/1/0", "{found:?}");
    assert!(found[0].message.contains("already covers"));
}

#[test]
fn charts_are_limited() {
    let none = Assets::new();
    let slide = |series: usize, points: usize, extra: &str| {
        let one = format!(
            r#"{{"name": "s", "values": [{}]}}"#,
            vec!["1"; points].join(",")
        );
        format!(
            r#"{{"title": "x", "chart": {{"kind": "line", {extra} "series": [{}]}}}}"#,
            vec![one; series].join(",")
        )
    };
    let chart = |series: usize, points: usize, extra: &str| deck(&slide(series, points, extra));
    let limits = Limits {
        max_chart_series: 3,
        ..Limits::default()
    };
    edge(&chart(3, 2, ""), &chart(4, 2, ""), &none, &limits, "series");
    // The points of all series count together.
    let limits = Limits {
        max_chart_points: 12,
        ..Limits::default()
    };
    edge(
        &chart(3, 4, ""),
        &chart(3, 5, ""),
        &none,
        &limits,
        "values in all",
    );

    let two = |points: usize| format!("{0},{0}", slide(1, points, ""));
    let limits = Limits {
        max_total_chart_points: 10,
        ..Limits::default()
    };
    edge(
        &deck(&two(5)),
        &deck(&two(6)),
        &none,
        &limits,
        "all charts together",
    );

    let named = |n: usize| chart(1, 1, &format!(r#""categories": ["{}"],"#, "c".repeat(n)));
    let limits = Limits {
        max_chart_label_chars: 9,
        ..Limits::default()
    };
    edge(&named(9), &named(10), &none, &limits, "characters");
}

#[test]
fn a_small_input_cannot_make_a_huge_chart() {
    // Four thousand categories for one value: the rest is left out with a
    // warning, not written once per series and slice.
    let categories = vec![r#""""#; 4000].join(",");
    let series = vec![r#"{"name": "s", "values": [1]}"#; 60].join(",");
    let json = deck(&format!(
        r#"{{"title": "x", "chart": {{"kind": "pie", "categories": [{categories}], "series": [{series}]}}}}"#
    ));
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    assert!(out.warnings.iter().any(|w| w.message.contains("left out")));
    let pkg = sound(&out.pptx);
    let chart = text(&pkg, "/ppt/charts/chart1.xml");
    assert!(chart.len() < 200_000, "{} bytes", chart.len());
}

#[test]
fn what_cannot_be_drawn_is_said_before_writing() {
    // Five plots in one chart: checking has to say so, with the place.
    let kinds = [
        ("column", false),
        ("line", false),
        ("area", false),
        ("line", true),
        ("area", true),
        ("column", true),
    ];
    let series: Vec<String> = kinds
        .iter()
        .map(|(kind, second)| {
            format!(
                r#"{{"name": "s", "kind": "{kind}", "values": [1, 2]{}}}"#,
                if *second {
                    r#", "axis": "secondary""#
                } else {
                    ""
                }
            )
        })
        .collect();
    let json = deck(&format!(
        r#"{{"title": "x", "chart": {{"kind": "column", "series": [{}]}}}}"#,
        series.join(",")
    ));
    let found = check(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap_err();
    assert_eq!(found.problems[0].path, "/slides/0/chart", "{found}");
    assert!(found.problems[0].message.contains("four plots"), "{found}");
}

#[test]
fn time_is_limited() {
    let json = deck(r#"{"title": "x", "bullets": ["a", "b"]}"#);
    let limits = Limits {
        max_time: Some(Duration::ZERO),
        ..Limits::default()
    };
    let found = errors(&json, &Assets::new(), &limits);
    assert!(found[0].message.contains("took longer"), "{found:?}");
    let limits = Limits {
        max_time: None,
        ..Limits::default()
    };
    assert!(render(json.as_bytes(), &Assets::new(), &limits).is_ok());
}

#[test]
fn many_links_parts_and_shapes_stay_quick() {
    let started = Instant::now();
    // Thousands of different links on one slide.
    let links: Vec<String> = (0..6000)
        .map(|i| format!(r#"{{"type": "link", "to": "https://example.com/{i}", "text": "x"}}"#))
        .collect();
    let json = roomy(&format!(
        r#"{{"layout": "blank", "content": [[" ", {}]]}}"#,
        links.join(",")
    ));
    let limits = Limits {
        max_text_bytes: 1 << 20,
        ..Limits::default()
    };
    let out = render(json.as_bytes(), &Assets::new(), &limits).unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    assert_eq!(
        pkg.rels("/ppt/slides/slide1.xml")
            .unwrap()
            .iter()
            .filter(|r| r.external)
            .count(),
        6000
    );

    // Hundreds of charts: each brings two parts with names to find.
    let chart =
        r#"{"title": "x", "chart": {"kind": "line", "series": [{"name": "s", "values": [1, 2]}]}}"#;
    let json = deck(&vec![chart; 300].join(","));
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    assert_eq!(out.slides, 300);

    // Many shapes on one slide, all on top of each other.
    let one =
        r#"{"type": "text", "content": "          ", "x": 10, "y": 10, "width": 50, "height": 50}"#;
    let json = deck(&format!(
        r#"{{"layout": "blank", "elements": [{}]}}"#,
        vec![one; 2000].join(",")
    ));
    render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(120),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn small_mistakes_are_refused_with_their_place() {
    let none = Assets::new();
    let limits = Limits::default();
    let at = |slides: &str| {
        let found = errors(&deck(slides), &none, &limits);
        assert_eq!(found.len(), 1, "{found:?}");
        (found[0].path.clone(), found[0].message.clone())
    };
    // A height below zero.
    let (path, message) =
        at(r#"{"title": "x", "content": [{"type": "text", "content": "x", "height": -100}, "y"]}"#);
    assert_eq!(path, "/slides/0/content/0/height");
    assert!(message.contains("more than zero"));
    // A marker nobody can see.
    let (path, _) =
        at(r#"{"title": "x", "content": {"type": "list", "marker": "\u0001", "items": ["a"]}}"#);
    assert_eq!(path, "/slides/0/content/marker");
    // A language that is none, however long.
    let json = format!(
        r#"{{"kheru": 1, "lang": "{}", "slides": [{{"title": "x"}}]}}"#,
        "x".repeat(100_000)
    );
    let found = errors(&json, &none, &limits);
    assert_eq!(found[0].path, "/lang");
    assert!(found[0].message.len() < 200);
}

#[test]
fn problems_are_short_and_carry_no_control_characters() {
    let key = format!("bad\u{1b}[31m\\n{}", "k".repeat(5000));
    let json = format!(r#"{{"kheru": 1, "slides": [{{"title": "x", "{key}": 1}}]}}"#);
    let json = json.replace("\u{1b}", "\\u001b");
    let found = errors(&json, &Assets::new(), &Limits::default());
    assert!(!found.is_empty());
    for p in &found {
        let all = format!("{p}");
        assert!(all.len() < 1500, "{}", all.len());
        assert!(!all.chars().any(char::is_control), "{all:?}");
    }
}

#[test]
fn more_problems_than_are_shown_are_counted() {
    let bad = r#"{"type": "shape", "shape": "rect", "width": -1}"#;
    let json = deck(&format!(
        r#"{{"layout": "blank", "content": [{}]}}"#,
        vec![bad; 150].join(",")
    ));
    let found = errors(&json, &Assets::new(), &Limits::default());
    let last = found.last().unwrap();
    assert!(
        last.message.contains("more problems are not shown"),
        "{last}"
    );
    assert!(last.message.starts_with("50 "), "{last}");
}

#[test]
fn links_are_written_as_plain_addresses() {
    let json = deck(
        r#"{"title": "x", "content": [["See ", {"type": "link", "to": "https://example.com/straße?q={a}", "text": "here"}]]}"#,
    );
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let rels = pkg.rels("/ppt/slides/slide1.xml").unwrap();
    let link = rels.iter().find(|r| r.external).unwrap();
    assert_eq!(link.target, "https://example.com/stra%C3%9Fe?q=%7Ba%7D");
    for refused in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "\\\\\\\\server\\\\share",
        "https://a b",
    ] {
        let json = deck(&format!(
            r#"{{"title": "x", "content": [["See ", {{"type": "link", "to": "{refused}", "text": "here"}}]]}}"#
        ));
        assert!(
            render(json.as_bytes(), &Assets::new(), &Limits::default()).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn a_placeholder_for_charts_holds_only_charts() {
    let table = deck(r#"{"title": "x", "layout": "chart", "table": {"rows": [["a"]]}}"#);
    let out = render(table.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let slide = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    assert!(!slide.contains(r#"type="chart""#), "{slide}");
    let chart = deck(
        r#"{"title": "x", "chart": {"kind": "line", "series": [{"name": "s", "values": [1, 2]}]}}"#,
    );
    let out = render(chart.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let slide = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    assert!(slide.contains(r#"type="chart""#), "{slide}");
}

#[test]
fn measuring_words_does_not_use_up_paragraphs() {
    let label = "word ".repeat(200);
    let item = format!(r#"{{"value": "1", "label": "{label}", "icon": "star"}}"#);
    let slide = format!(r#"{{"title": "T", "numbers": [{item}, {item}]}}"#);
    let limits = Limits {
        max_paragraphs: 60,
        ..Limits::default()
    };
    let found = errors(&deck(&slide), &Assets::new(), &limits);
    assert!(found.is_empty(), "{found:?}");
}

/// Looking for what was meant is work, and not done for problems that nobody
/// is shown.
#[test]
fn wrong_references_cost_little() {
    let formulas: Vec<String> = (0..1000)
        .map(|i| format!(r#"{{"type": "equation", "tex": "a", "label": "{i:a>64}"}}"#))
        .collect();
    let wrong = format!(r#"{{"type": "ref", "to": "{}"}}"#, "b".repeat(64));
    let json = format!(
        r#"{{"kheru": 1, "slides": [{{"title": "T", "content": [{}, [{}]]}}]}}"#,
        formulas.join(","),
        vec![wrong; 20_000].join(",")
    );
    let start = std::time::Instant::now();
    let problems = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_err()
        .problems;
    assert!(
        problems[0].message.contains("no formula has the label"),
        "{}",
        problems[0]
    );
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
