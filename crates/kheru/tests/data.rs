//! Data filled into a presentation: placeholders, repetition, conditions,
//! in a new presentation and in a file that is changed.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, check_with_data, expand, render, render_with_data};
use serde_json::json;

const REPORT: &str = r#"{
  "kheru": 1, "lang": "en-GB",
  "data": {"name": "Example Ltd", "day": "2026-12-18", "rate": 0.19,
           "regions": [{"name": "North", "revenue": 1840000.5, "months": [1, 2, 3]},
                       {"name": "South", "revenue": 1210000, "months": [3, 2, 1]}]},
  "let": {"total": "sum(regions.*.revenue)"},
  "slides": [
    {"title": "{{name}}", "subtitle": "{{ day | date:long }}"},
    {"type": "each", "in": "regions", "as": "r", "index": "n", "content": [
      {"title": "{{n}}. {{r.name}}",
       "bullets": ["Revenue {{ r.revenue | currency:EUR }}", "Tax rate {{ rate | percent }}"],
       "notes": "Notes for {{r.name}}"},
      {"type": "if", "test": "r.revenue > 1500000", "content": [
        {"title": "{{r.name}} in detail",
         "chart": {"kind": "line", "series": [{"name": "{{r.name}}", "values": "{{r.months}}"}]}}]}
    ]},
    {"title": "Total", "bullets": ["{{ total | number:2 }}"]}
  ]
}"#;

fn slides(pptx: &[u8]) -> Vec<String> {
    let pkg = sound(pptx);
    (1..)
        .map(|n| format!("/ppt/slides/slide{n}.xml"))
        .take_while(|name| pkg.contains(name))
        .map(|name| text(&pkg, &name))
        .collect()
}

#[test]
fn slides_are_repeated_over_data_and_values_are_formatted() {
    let out = render(REPORT.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    // Title, North, North in detail, South, total.
    assert_eq!(out.slides, 5);
    let s = slides(&out.pptx);
    assert!(
        s[0].contains("Example Ltd") && s[0].contains("18 December 2026"),
        "{}",
        s[0]
    );
    assert!(
        s[1].contains("1. North") && s[1].contains("Revenue €1,840,000.50"),
        "{}",
        s[1]
    );
    assert!(s[1].contains("Tax rate 19%"));
    assert!(s[2].contains("North in detail"));
    assert!(
        s[3].contains("2. South") && s[4].contains("3,050,000.50"),
        "{}",
        s[4]
    );
    // The values of the chart came from the data as numbers.
    let pkg = sound(&out.pptx);
    let chart = pkg
        .names()
        .find(|n| n.contains("/charts/chart"))
        .unwrap()
        .to_owned();
    assert!(text(&pkg, &chart).contains("<c:v>3</c:v>"));
    for name in pkg.names().filter(|n| n.ends_with(".xml")) {
        assert!(!text(&pkg, name).contains("{{"), "{name}");
    }

    // The same in German: the language decides how numbers and dates read.
    let german = REPORT.replace("en-GB", "de-DE");
    let out = render(german.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let s = slides(&out.pptx);
    assert!(s[0].contains("18. Dezember 2026"), "{}", s[0]);
    assert!(
        s[1].contains("1.840.000,50\u{a0}€") && s[1].contains("19\u{a0}%"),
        "{}",
        s[1]
    );
}

#[test]
fn data_handed_over_is_laid_over_the_data_of_the_document() {
    let data =
        json!({"name": "Other plc", "regions": [{"name": "East", "revenue": 5, "months": [1]}]});
    let out = render_with_data(
        REPORT.as_bytes(),
        Some(&data),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.slides, 3);
    let s = slides(&out.pptx);
    assert!(s[0].contains("Other plc") && s[1].contains("1. East"));
    // What the data holds is text, never a placeholder or markup.
    let data = json!({"name": "{{rate}} <b> & \"quotes\""});
    let out = render_with_data(
        REPORT.as_bytes(),
        Some(&data),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap();
    assert!(slides(&out.pptx)[0].contains("{{rate}} &lt;b&gt; &amp;"));
    // Data must be an object.
    let err = render_with_data(
        REPORT.as_bytes(),
        Some(&json!([1])),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(err.problems[0].message.contains("not an object"), "{err}");
}

#[test]
fn a_document_without_data_is_not_searched_for_placeholders() {
    let json = r#"{"kheru": 1, "slides": [{"title": "Write {{name}} for a name"}]}"#;
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    assert!(slides(&out.pptx)[0].contains("Write {{name}} for a name"));
}

#[test]
fn what_is_wrong_with_the_data_is_said_with_its_place() {
    let problems = |json: &str| {
        render(json.as_bytes(), &Assets::new(), &Limits::default())
            .unwrap_err()
            .problems
    };
    let p = problems(r#"{"kheru": 1, "data": {"total": 1}, "slides": [{"title": "{{totl}}"}]}"#);
    assert_eq!(p[0].path, "/slides/0/title");
    assert!(
        p[0].hint.as_deref().unwrap_or("").contains("total"),
        "{p:?}"
    );
    let p = problems(
        r#"{"kheru": 1, "data": {}, "slides": [{"type": "each", "in": "rows", "content": []}]}"#,
    );
    assert!(p[0].path.starts_with("/slides/0"), "{p:?}");
    let p = problems(
        r#"{"kheru": 1, "data": {"a": 1}, "let": {"b": "b + a"}, "slides": [{"title": "x"}]}"#,
    );
    assert_eq!(p[0].path, "/let/b");
    // A problem of the filled document names its place in the filled document.
    let p = problems(
        r#"{"kheru": 1, "data": {"n": [1, 2]}, "slides": [
            {"type": "each", "in": "n", "content": [{"title": "T", "wrong": true}]}]}"#,
    );
    assert_eq!(p[0].path, "/slides/0/wrong");
    assert_eq!(p[1].path, "/slides/1/wrong");
    let filled = expand(
        br#"{"kheru": 1, "data": {"n": [1, 2]}, "slides": [{"type": "each", "in": "n", "content": [{"title": "T{{item}}"}]}]}"#,
        None,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(
        filled,
        json!({"kheru": 1, "slides": [{"title": "T1"}, {"title": "T2"}]})
    );
}

#[test]
fn filling_cannot_run_away() {
    // A list of a thousand, repeated in itself three times.
    let list: Vec<u32> = (0..1000).collect();
    let json = json!({"kheru": 1, "data": {"n": list}, "slides": [{"title": "x", "bullets": [
        {"type": "each", "in": "n", "content": [
            {"type": "each", "in": "n", "content": [
                {"type": "each", "in": "n", "content": ["{{item}}"]}]}]}]}]});
    let started = std::time::Instant::now();
    let err = render(
        json.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(started.elapsed().as_secs() < 30);
    assert!(err.problems.len() <= 101, "{}", err.problems.len());
    // More slides than a presentation may have.
    let json = json!({"kheru": 1, "data": {"n": list}, "slides": [
        {"type": "each", "in": "n", "content": [{"title": "{{item}}"}]}]});
    let err = render(
        json.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(err.problems[0].path, "/slides");
}

/// A file with placeholders in its text, as a company would keep it.
fn form() -> Assets {
    let json = r#"{"kheru": 1, "slides": [
        {"title": "Offer for {{customer}}", "subtitle": "{{ day | date:long }}", "notes": "Old"},
        {"title": "Price", "bullets": ["{{ price | currency:EUR }} net", ["Valid ", {"type": "strong", "text": "{{days}}"}, " days, {{ cust", "omer }}"]]},
        {"title": "No placeholders here"}
    ]}"#;
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let mut assets = Assets::new();
    assets.insert("form.pptx".into(), out.pptx);
    assets
}

#[test]
fn placeholders_in_a_file_are_filled() {
    let json = r#"{"kheru": 1, "lang": "de", "edit": "form.pptx",
        "data": {"customer": "Muster & Söhne", "day": "2026-12-18", "price": 1234.5, "days": 30},
        "changes": [{"fill": true}, {"slide": 1, "notes": "For {{customer}}"}]}"#;
    let out =
        render(json.as_bytes(), &form(), &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    let s = slides(&out.pptx);
    assert!(s[0].contains("Offer for Muster &amp; Söhne"), "{}", s[0]);
    assert!(s[0].contains("18. Dezember 2026"));
    assert!(s[1].contains("1.234,50\u{a0}€ net"), "{}", s[1]);
    // The format of the piece a placeholder stood in stays, and one that
    // was split over two pieces is found.
    assert!(
        s[1].contains("<a:t>30</a:t>") && s[1].contains("days, Muster"),
        "{}",
        s[1]
    );
    assert!(!s.concat().contains("{{"));
    let pkg = sound(&out.pptx);
    let notes = pkg.targets_by_type("/ppt/slides/slide1.xml", kheru_ooxml::ns::rel::NOTES_SLIDE);
    assert!(text(&pkg, &notes[0]).contains("For Muster &amp; Söhne"));

    // Data handed over, and one slide only.
    let json = r#"{"kheru": 1, "edit": "form.pptx", "changes": [{"slide": 1, "fill": true}]}"#;
    let data = json!({"customer": "Ada", "day": "2026-01-02"});
    let out = render_with_data(json.as_bytes(), Some(&data), &form(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let s = slides(&out.pptx);
    assert!(
        s[0].contains("Offer for Ada") && s[1].contains("{{ price"),
        "{}",
        s[1]
    );
}

#[test]
fn what_cannot_be_filled_is_said() {
    let run = |json: &str, data: Option<&serde_json::Value>| {
        check_with_data(json.as_bytes(), data, &form(), &Limits::default())
    };
    // A value the file asks for is missing.
    let json = r#"{"kheru": 1, "edit": "form.pptx", "data": {"customer": "Ada", "day": "2026-01-02"},
        "changes": [{"fill": true}]}"#;
    let p = run(json, None).unwrap_err().problems;
    assert_eq!(p[0].path, "/changes/0/fill");
    assert!(
        p[0].message.contains("slide 2") && p[0].message.contains("price"),
        "{p:?}"
    );
    // No data at all.
    let json = r#"{"kheru": 1, "edit": "form.pptx", "changes": [{"fill": true}]}"#;
    let p = run(json, None).unwrap_err().problems;
    assert!(p[0].message.contains("no data"), "{p:?}");
    // Nothing to fill on the slide.
    let json = r#"{"kheru": 1, "edit": "form.pptx", "changes": [{"slide": 3, "fill": true}]}"#;
    let w = run(json, Some(&json!({"a": 1}))).unwrap();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].path, "/changes/0/fill");
}

/// Fills a document and says how it went, and that it did not take long.
fn quick(doc: &serde_json::Value) -> Result<serde_json::Value, Vec<kheru::Problem>> {
    let started = std::time::Instant::now();
    // The filling alone: what comes out need not be a presentation.
    let out = kheru::fill::expand(doc, None, &Limits::default().data).map(|(filled, _)| filled);
    let took = started.elapsed();
    assert!(took.as_secs() < 20, "filling took {took:?}");
    out
}

fn stopped_by(doc: &serde_json::Value, word: &str) {
    let problems = quick(doc).expect_err("a limit should have been reached");
    assert!(
        problems.iter().any(|p| p.message.contains(word)),
        "{problems:?}"
    );
    assert!(problems.len() <= 100);
}

#[test]
fn repetition_that_gives_nothing_still_costs() {
    let list: Vec<u32> = (0..400).collect();
    // 64 million rounds that write nothing.
    stopped_by(
        &json!({"kheru": 1, "data": {"l": list}, "slides": [{"title": "x"},
            {"type": "each", "in": "l", "content": [
                {"type": "each", "in": "l", "content": [
                    {"type": "each", "in": "l", "content": []}]}]}]}),
        "too much calculation",
    );
    // Components that use each other a thousand times each, seven deep.
    let mut components = serde_json::Map::new();
    for i in 0..7 {
        let uses: Vec<serde_json::Value> = (0..1000)
            .map(|_| json!({"type": "use", "component": format!("c{}", i + 1)}))
            .collect();
        components.insert(format!("c{i}"), json!({"content": uses}));
    }
    components.insert("c7".into(), json!({"content": []}));
    stopped_by(
        &json!({"kheru": 1, "components": components,
            "slides": [{"title": "x"}, {"type": "use", "component": "c0"}]}),
        "too much calculation",
    );
    // A hundred calculated values, put in order again for every round.
    let lets: serde_json::Map<String, serde_json::Value> = (0..100)
        .map(|i| (format!("v{i}"), json!(format!("{} + 1", "x".repeat(900)))))
        .collect();
    let long: Vec<u32> = (0..3000).collect();
    stopped_by(
        &json!({"kheru": 1, "data": {"l": long, "none": []}, "slides": [{"title": "x"},
            {"type": "each", "in": "l", "content": [
                {"type": "each", "in": "l", "content": [
                    {"type": "each", "in": "none", "let": lets, "content": []}]}]}]}),
        "too much calculation",
    );
    // Looking for a name that is not there, among very many, again and again.
    let mut data: serde_json::Map<String, serde_json::Value> = (0..50_000)
        .map(|i| (format!("name{i}"), json!(i)))
        .collect();
    data.insert("l".into(), json!((0..3000).collect::<Vec<u32>>()));
    stopped_by(
        &json!({"kheru": 1, "data": data, "slides": [{"title": "x"},
            {"type": "each", "in": "l", "content": [
                {"type": "each", "in": "l", "content": [
                    {"type": "if", "test": "nope", "content": []}]}]}]}),
        "too much calculation",
    );
}

#[test]
fn text_cannot_be_hoarded_while_calculating() {
    let many = |name: &str| vec![name; 400].join("+");
    let problems = quick(&json!({"kheru": 1, "data": {"s": "x"},
        "let": {"a": many("s"), "b": many("a"), "c": many("b"), "d": many("c")},
        "slides": [{"title": "{{ count(d) }}"}]}))
    .unwrap_err();
    assert!(
        problems[0].message.contains("longer than 1 MB"),
        "{problems:?}"
    );
    // The same in a test, with a text that is long to begin with.
    let test = format!("{} == 1", vec!["s"; 490].join("+"));
    let tests: Vec<serde_json::Value> = (0..200)
        .map(|_| json!({"type": "if", "test": test, "content": []}))
        .collect();
    let problems = quick(&json!({"kheru": 1, "data": {"s": "y".repeat(200_000)},
        "slides": [{"title": "x", "bullets": tests}]}))
    .unwrap_err();
    assert!(problems.len() <= 100, "{}", problems.len());
    // Names count as text of the filled document.
    let list: Vec<u32> = (0..3000).collect();
    let mut entry = serde_json::Map::new();
    entry.insert("k".repeat(100_000), json!(1));
    stopped_by(
        &json!({"kheru": 1, "data": {"l": list}, "slides": [{"title": "x", "bullets": [
            {"type": "each", "in": "l", "content": [entry]}]}]}),
        "bytes of text",
    );
    // Many long values in one text.
    let text = "{{s}}".repeat(200);
    stopped_by(
        &json!({"kheru": 1, "data": {"s": "y".repeat(1_000_000)},
            "slides": [{"title": text}]}),
        "bytes of text",
    );
}

#[test]
fn a_list_handed_to_a_component_is_not_copied_at_every_look() {
    let big: Vec<u32> = (0..20_000).collect();
    let doc = json!({"kheru": 1, "data": {"big": big},
        "components": {"c": {"params": {"rows": []}, "content": [
            {"type": "each", "in": "rows", "content": [
                {"type": "if", "test": "count(rows) < 0", "content": []}]}]}},
        "slides": [{"title": "x"}, {"type": "use", "component": "c", "with": {"rows": "{{big}}"}}]});
    // It ends soon, with a result or at the limit.
    let _ = quick(&doc);
}

/// Whether it was said that the data may not bring a part of the document.
fn brings(problems: &[kheru::Problem]) -> bool {
    let message = &problems[0].message;
    message.contains("bring elements") || message.contains("object")
}

#[test]
fn data_gives_values_and_never_parts_of_a_presentation() {
    let picture = json!({"type": "picture", "src": "secret.png"});
    // An object of the data cannot stand in the document.
    for at in [json!("{{x}}"), json!(["{{x}}"]), json!(["{{list}}"])] {
        let problems = quick(
            &json!({"kheru": 1, "data": {"x": picture, "list": [[picture]]},
            "slides": [{"title": "T", "content": at}]}),
        )
        .unwrap_err();
        assert!(brings(&problems), "{problems:?}");
    }
    // Nor as an entry of a list that is gone through.
    let problems = quick(&json!({"kheru": 1, "data": {"list": [picture]}, "slides": [
        {"title": "T", "content": [{"type": "each", "in": "list", "content": ["{{item}}"]}]}]}))
    .unwrap_err();
    assert!(brings(&problems), "{problems:?}");
    // A component takes a record of the data, and still cannot put it in whole.
    let component = |content: serde_json::Value| {
        json!({"kheru": 1, "data": {"x": {"name": "Ada", "src": "secret.png"}},
            "components": {"c": {"params": {"who": null}, "content": [content]}},
            "slides": [{"title": "T", "bullets": [
                {"type": "use", "component": "c", "with": {"who": "{{x}}"}}]}]})
    };
    let filled = quick(&component(json!("Name: {{who.name}}"))).unwrap();
    assert_eq!(filled["slides"][0]["bullets"], json!(["Name: Ada"]));
    let problems = quick(&component(json!("{{who}}"))).unwrap_err();
    assert!(brings(&problems), "{problems:?}");
    // What the author writes into a component goes in as it is, with the
    // values of the data as text inside.
    let filled = quick(&json!({"kheru": 1, "data": {"name": "<Ada>"},
        "components": {"card": {"params": {"body": []}, "content": [
            {"type": "each", "in": "body", "as": "part", "content": ["{{part}}"]}]}},
        "slides": [{"title": "T", "content": [
            {"type": "use", "component": "card",
             "with": {"body": [{"type": "text", "text": "Hello {{name}}"}]}}]}]}))
    .unwrap();
    assert_eq!(
        filled["slides"][0]["content"],
        json!([{"type": "text", "text": "Hello <Ada>"}])
    );
    // Lists of numbers and of texts pass: a chart and a table need them.
    let filled = quick(
        &json!({"kheru": 1, "data": {"v": [1, 2.5, null], "rows": [["a", "b"]]},
        "slides": [{"title": "T", "values": "{{v}}", "rows": "{{rows}}"}]}),
    )
    .unwrap();
    assert_eq!(filled["slides"][0]["values"], json!([1, 2.5, null]));
    assert_eq!(filled["slides"][0]["rows"], json!([["a", "b"]]));
}

#[test]
fn numbers_and_paths_are_read_as_written() {
    let filled = quick(&json!({"kheru": 1,
        "data": {"tiny": 1e-45, "big": 1e30, "m": [[1, 2], [3, 4]]},
        "slides": [{"title": "tiny={{tiny}} big={{big}}", "big": "{{big}}",
                    "a": "{{m.1.0}}", "b": "{{m.0.1}}", "c": "{{ m.1.0 + 0.5 }}"}]}))
    .unwrap();
    let slide = &filled["slides"][0];
    assert_eq!(slide["title"], "tiny=0 big=1e+30");
    assert_eq!(slide["big"], json!(1e30));
    assert_eq!(
        (&slide["a"], &slide["b"], &slide["c"]),
        (&json!(3), &json!(2), &json!(3.5))
    );
    // A number too large cannot be calculated with, and that is said.
    let problems = quick(&json!({"kheru": 1, "data": {"big": 1e30},
        "slides": [{"title": "{{ big + 1 }}"}]}))
    .unwrap_err();
    assert!(problems[0].message.contains("too large"), "{problems:?}");
}

#[test]
fn the_language_is_known_before_the_data() {
    // One text of the data may name the language; nothing is calculated.
    let filled = quick(&json!({"kheru": 1, "lang": "{{l}}", "data": {"l": "de"},
        "slides": [{"title": "{{ 1.5 | number:1 }}"}]}))
    .unwrap();
    assert_eq!(
        (&filled["lang"], &filled["slides"][0]["title"]),
        (&json!("de"), &json!("1,5"))
    );
    for lang in ["{{ l + 'x' }}", "{{missing}}", "{{n}}", "{{l}}-CH"] {
        let problems = quick(&json!({"kheru": 1, "lang": lang,
            "data": {"l": "de", "n": 1},
            "slides": [{"title": "{{ 1.5 | number:1 }}"}]}))
        .unwrap_err();
        assert_eq!(problems[0].path, "/lang", "{lang}");
    }
    // What stands there is a language, not another placeholder.
    let nested = json!({"kheru": 1, "lang": "{{nested}}", "data": {"l": "de", "nested": "{{l}}"},
        "slides": [{"title": "x"}]});
    let failure = render(
        &serde_json::to_vec(&nested).unwrap(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(failure.problems[0].path, "/lang");
    let filled = quick(&json!({"kheru": 1, "lang": "de-Latn-CH", "data": {},
        "slides": [{"title": "{{ 1234.5 | number:1 }}"}]}))
    .unwrap();
    assert_eq!(filled["slides"][0]["title"], "1’234.5");
}

#[test]
fn what_the_data_holds_is_not_read_as_a_placeholder_in_a_file() {
    let data = json!({"customer": "{{secret}}", "day": "2026-01-02", "price": 1, "days": 1,
        "secret": "TOPSECRET"});
    for changes in [
        json!([{"slide": 1, "title": "Hello {{customer}}"}, {"slide": 1, "fill": true}]),
        json!([{"slide": 1, "replace": {"Offer": "{{customer}}"}, "fill": true}]),
        json!([{"slide": 1, "fill": true}, {"slide": 1, "fill": true}, {"fill": true}]),
        json!([{"slide": 1, "texts": {"Title 2": "{{customer}}"}}, {"fill": true}]),
    ] {
        let doc = json!({"kheru": 1, "edit": "form.pptx", "changes": changes});
        let out = render_with_data(
            doc.to_string().as_bytes(),
            Some(&data),
            &form(),
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{f}"));
        let all = slides(&out.pptx).concat();
        assert!(!all.contains("TOPSECRET"), "{changes}");
        assert!(all.contains("{{secret}}"), "{changes}");
    }
}

#[test]
fn braces_meant_as_text_and_too_many_placeholders_in_a_file() {
    let make = |title: &str| {
        let doc = json!({"kheru": 1, "slides": [{"title": title}]});
        let out = render(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap();
        let mut assets = Assets::new();
        assets.insert("f.pptx".into(), out.pptx);
        assets
    };
    let edit = r#"{"kheru": 1, "edit": "f.pptx", "data": {"a": "A"}, "changes": [{"fill": true}]}"#;
    let out = render(
        edit.as_bytes(),
        &make("{{a}} and \\{{a}} stay"),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert!(
        slides(&out.pptx)[0].contains("A and {{a}} stay"),
        "{}",
        slides(&out.pptx)[0]
    );
    // More placeholders than are filled on one slide: said, not passed over.
    let many: String = (0..2100).map(|i| format!("{{{{a{i}}}}}")).collect();
    let err = render(edit.as_bytes(), &make(&many), &Limits::default()).unwrap_err();
    assert_eq!(err.problems[0].path, "/changes/0/fill");
    assert!(
        err.problems[0]
            .message
            .contains("more than 2000 placeholders"),
        "{err}"
    );
    let long = format!("{{{{ {} }}}}", "a".repeat(1200));
    let err = render(edit.as_bytes(), &make(&long), &Limits::default()).unwrap_err();
    assert!(
        err.problems[0].message.contains("longer than 1000 bytes"),
        "{err}"
    );
}
