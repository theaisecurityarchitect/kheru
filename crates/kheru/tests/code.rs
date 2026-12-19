//! Program code: colours, numbers, marks and sizes.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, check, render};
use serde_json::{Value, json};

fn make(doc: &Value) -> (Output, Vec<String>) {
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let slides = (1..)
        .map(|n| format!("/ppt/slides/slide{n}.xml"))
        .take_while(|name| pkg.contains(name))
        .map(|name| text(&pkg, &name))
        .collect();
    (out, slides)
}

fn slide(code: Value) -> Value {
    json!({"kheru": 1, "slides": [{"title": "T", "code": code}]})
}

fn errors(code: Value) -> Vec<String> {
    check(
        slide(code).to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .err()
    .map(|f| f.problems.iter().map(ToString::to_string).collect())
    .unwrap_or_default()
}

const RUST: &str = "fn main() {\n\n    let x = 1; // one\n}\n";

#[test]
fn code_keeps_its_spaces_and_gets_colours() {
    let (out, slides) = make(&slide(json!({"text": RUST, "language": "rust"})));
    assert_eq!(out.warnings, Vec::new());
    let xml = &slides[0];
    for piece in ["    ", "fn", "main", "// one"] {
        assert!(
            xml.contains(&format!("<a:t>{piece}</a:t>")),
            "{piece}: {xml}"
        );
    }
    assert!(xml.contains(r#"typeface="Consolas""#));
    // Keyword and comment differ from the rest.
    assert!(xml.contains("C2253A") && xml.contains("6A6A72"), "{xml}");
    // The height of the lines does not depend on the font.
    assert!(xml.contains("<a:lnSpc><a:spcPts"), "{xml}");
    // Not numbered unless asked for, and not a list.
    assert!(!xml.contains("buAutoNum"));
    // Without a language there is one colour.
    let (_, slides) = make(&slide(json!(RUST)));
    assert!(!slides[0].contains("C2253A"));
}

#[test]
fn lines_are_numbered_and_marked() {
    let doc = slide(json!({"text": RUST, "line-numbers": true, "first_line": 9,
        "marked_lines": [9, 10, 12]}));
    let (out, slides) = make(&doc);
    assert_eq!(out.warnings, Vec::new());
    let xml = &slides[0];
    let number = r#"<a:buAutoNum type="arabicPlain" startAt="9"/>"#;
    assert_eq!(xml.matches(number).count(), 4, "{xml}");
    // An empty line holds a space, or PowerPoint would not count it.
    assert!(xml.contains("<a:t> </a:t>"));
    // Lines that follow each other share a mark.
    assert_eq!(xml.matches("FFF0B3").count(), 2);
    assert_eq!(xml.matches("<p:grpSp>").count(), 1);
}

#[test]
fn the_colours_can_be_read_on_every_background() {
    for theme in ["default", "midnight"] {
        for fill in ["#808080", "#1e40af", "#ffffff", "#fde68a"] {
            let mut doc = slide(json!({"text": RUST, "language": "rust", "fill": fill,
                "line_numbers": true, "marked_lines": [1, 3]}));
            if theme != "default" {
                doc["theme"] = json!(theme);
            }
            assert_eq!(make(&doc).0.warnings, Vec::new(), "{theme} {fill}");
        }
    }
}

#[test]
fn it_stands_in_a_line_or_alone() {
    let content = |c: Value| json!({"kheru": 1, "slides": [{"title": "T", "content": c}]});
    let code = json!({"type": "code", "text": "a()"});
    // Among text it is a piece of the line.
    let (_, slides) = make(&content(json!(["Call ", code, " now."])));
    assert!(slides[0].contains("Consolas") && !slides[0].contains(r#"name="Code "#));
    // Alone, or with settings of a block, it is a box.
    for c in [
        json!([code]),
        json!(code),
        json!(["Call:", {"type": "code", "text": "a()", "language": "c"}]),
        json!(["Call:", {"type": "code", "text": "a()\nb()"}]),
    ] {
        let (_, slides) = make(&content(c.clone()));
        assert!(slides[0].contains(r#"name="Code "#), "{c}");
    }
}

#[test]
fn it_is_made_smaller_and_says_when_it_does_not_fit() {
    let size = |xml: &str| {
        let at = xml.find(r#"name="Code "#).unwrap();
        let at = at + xml[at..].find(r#" sz=""#).unwrap() + 5;
        xml[at..].split('"').next().unwrap().parse::<u32>().unwrap()
    };
    let short = make(&slide(json!("a()")));
    assert_eq!(size(&short.1[0]), 1600);
    let some = make(&slide(json!(vec!["a()"; 20].join("\n"))));
    assert!(size(&some.1[0]) < 1600 && some.0.warnings.is_empty());
    // One long line is broken before all others become tiny.
    let long = make(&slide(json!(format!("a()\n{}", "word ".repeat(60)))));
    assert_eq!(size(&long.1[0]), 1200);
    let much = make(&slide(json!(vec!["a()"; 90].join("\n"))));
    assert!(
        much.0
            .warnings
            .iter()
            .any(|w| w.message.contains("the code needs")),
        "{:?}",
        much.0.warnings
    );
}

#[test]
fn mistakes_are_told() {
    let (out, _) = make(&slide(
        json!({"text": "a", "language": "rusty", "marked_lines": [7]}),
    ));
    let said: Vec<String> = out.warnings.iter().map(ToString::to_string).collect();
    assert!(
        said[0].contains("/slides/0/code/language") && said[0].contains("rust"),
        "{said:?}"
    );
    assert!(said[1].contains("there is no line 7"), "{said:?}");
    assert!(errors(json!({"text": "a", "first_line": 0}))[0].contains("1 to 32767"));
    assert!(errors(json!({"text": "a", "tab": 0}))[0].contains("1 to 16"));
    assert!(errors(json!({"text": "a".repeat(30_000)}))[0].contains("longer than"));
    assert!(errors(json!({"language": "c"}))[0].contains("\"text\" is missing"));
    assert!(
        errors(json!({"text": "a", "line-numbers": true, "line_numbers": true}))[0]
            .contains("there twice")
    );
}

/// The highest shape of a slide that is not the title, in points.
fn reach(slide: &str) -> f64 {
    let mut lowest: f64 = 0.0;
    for part in slide.split("<a:off ").skip(1) {
        let n = |attr: &str| -> f64 {
            let from = part.find(attr).unwrap() + attr.len();
            part[from..].split('"').next().unwrap().parse().unwrap()
        };
        lowest = lowest.max((n("y=\"") + n("cy=\"")) / 12700.0);
    }
    lowest
}

#[test]
fn what_the_author_sets_counts_when_room_is_measured() {
    let ten = "a = 1\n".repeat(10);
    let plain = make(&slide(json!({"text": ten, "size": 14}))).1;
    let wide = make(&slide(json!({"text": ten, "size": 14, "leading": 1.5}))).1;
    assert!(reach(&wide[0]) > reach(&plain[0]) + 40.0);

    // Too much for the slide: smaller letters, or a warning.
    let (out, slides) = make(&slide(
        json!({"text": ten, "leading": 3, "marked_lines": [10]}),
    ));
    assert!(reach(&slides[0]) <= 540.0 || !out.warnings.is_empty());
    assert!(!out.warnings.is_empty());

    // Room between the letters breaks the line, so the box is higher.
    let line = "W".repeat(70);
    let plain = make(&slide(json!({"text": line, "size": 16}))).1;
    let spread = make(&slide(json!({"text": line, "size": 16, "tracking": 10}))).1;
    assert!(reach(&spread[0]) > reach(&plain[0]) + 10.0);
}

#[test]
fn far_too_much_code_is_refused_quickly() {
    let text = "let a = 1;\n".repeat(1800);
    let blocks: Vec<Value> = (0..800)
        .map(|_| json!({"type": "code", "text": text, "language": "rust"}))
        .collect();
    let start = std::time::Instant::now();
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "content": blocks}]});
    assert!(
        check(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default()
        )
        .is_err()
    );
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
