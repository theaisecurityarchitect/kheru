//! Diagrams from Iteru, as shapes that can be changed.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, Problem, check, render};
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

fn problems(doc: &Value) -> Vec<Problem> {
    check(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .err()
    .map(|f| f.problems)
    .unwrap_or_default()
}

fn slide(source: &str) -> Value {
    json!({"kheru": 1, "slides": [{"title": "T", "diagram": source}]})
}

const ORDER: &str = "flowchart LR
    A([Order comes in]) --> B{In stock?}
    B -- yes --> C[Pack]
    B -- no --> D[Order from supplier]";

#[test]
fn nodes_hold_their_text_and_lines_hold_on_to_them() {
    let (out, slides) = make(&slide(ORDER));
    assert_eq!(out.warnings, Vec::new());
    let xml = &slides[0];
    // One group, with a description made from what it shows.
    assert_eq!(xml.matches("<p:grpSp>").count(), 1);
    assert!(
        xml.contains("flowchart: ") && xml.contains("In stock?, "),
        "{xml}"
    );
    // The text is inside the shape, not in a box on top of it.
    let at = xml.find(r#"prst="diamond""#).expect("a diamond");
    let rest = &xml[at..at + xml[at..].find("</p:sp>").unwrap()];
    assert!(rest.contains("<a:t>In stock?</a:t>"), "{rest}");
    // All three connections are attached at both ends, to shapes there are.
    assert_eq!(xml.matches("<a:stCxn").count(), 3);
    assert_eq!(xml.matches("<a:endCxn").count(), 3);
    for part in xml.split("Cxn id=\"").skip(1) {
        let id = &part[..part.find('"').unwrap()];
        assert!(xml.contains(&format!("<p:cNvPr id=\"{id}\"")), "{id}");
    }
    assert_eq!(xml.matches(r#"<a:tailEnd type="triangle""#).count(), 3);
    // Colours follow the theme.
    assert!(!xml.contains("srgbClr"), "{xml}");
}

#[test]
fn colours_and_links_of_the_diagram_are_kept() {
    let (_, slides) = make(&slide(
        "flowchart LR\n A[One] --> B[Two]\n style A fill:#ff8800,stroke:#222222\n click B href \"https://example.org/two\" \"More\"",
    ));
    assert!(
        slides[0].contains(r#"<a:srgbClr val="FF8800"/>"#),
        "{}",
        slides[0]
    );
    assert!(slides[0].contains("hlinkClick"));
    // A theme the diagram names wins over that of the slide.
    let (_, slides) = make(&slide(
        "%%{init: {\"theme\": \"forest\"}}%%\nflowchart LR\n A --> B",
    ));
    assert!(slides[0].contains("srgbClr"));
}

#[test]
fn every_way_to_write_it_works() {
    let element = json!({"type": "diagram", "source": ORDER, "alt": "How an order runs", "x": 60, "y": 140, "width": 500, "height": 300});
    let object = json!({"kind": "flowchart", "nodes": [{"id": "a", "label": "Start"}, {"id": "b", "label": "End"}], "edges": [{"from": "a", "to": "b"}]});
    let (_, slides) = make(&json!({"kheru": 1, "slides": [
        {"title": "T", "elements": [element]},
        {"title": "T", "diagram": {"source": object, "alt": "x"}},
        {"title": "T", "bullets": ["Beside it"], "diagram": ORDER},
        {"title": "T", "content": ["Above", {"type": "diagram", "source": ORDER}]},
    ]}));
    assert!(slides[0].contains(r#"descr="How an order runs""#));
    assert!(slides[1].contains("<a:t>Start</a:t>"), "{}", slides[1]);
    for s in &slides {
        assert!(s.contains("<p:cxnSp>"), "{s}");
    }
}

#[test]
fn braces_of_the_notation_are_no_placeholders() {
    let (_, slides) = make(&json!({"kheru": 1,
    "data": {"d": "flowchart LR\n A[From the data]", "name": "Filled"},
    "slides": [
        {"title": "{{name}}", "diagram": "flowchart LR\n A{{Prepare}} --> B"},
        {"title": "T", "diagram": "{{d}}"},
        {"title": "T", "diagram": {"source": "flowchart LR\n A{{Again}}"}},
        {"title": "T", "content": [{"type": "diagram", "source": "flowchart LR\n A{{Once more}}"}]},
    ]}));
    assert!(slides[0].contains("<a:t>Prepare</a:t>") && slides[0].contains("<a:t>Filled</a:t>"));
    assert!(slides[1].contains("<a:t>From the data</a:t>"));
    assert!(slides[2].contains("<a:t>Again</a:t>"));
    assert!(slides[3].contains("<a:t>Once more</a:t>"));
}

#[test]
fn mistakes_are_told_with_their_line() {
    let found = problems(&slide("flowchrt LR\n A --> B"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "/slides/0/diagram");
    assert!(found[0].message.starts_with("line 1, column 1: "));
    assert!(found[0].hint.as_deref().unwrap().contains("flowchart"));
    let found = problems(&json!({"kheru": 1, "slides": [{"title": "T",
        "diagram": {"source": {"kind": "flowchart", "nodes": [{"id": "a", "lable": "x"}]}}}]}));
    assert_eq!(found[0].path, "/slides/0/diagram/source/nodes/0/lable");
    let found = problems(&json!({"kheru": 1, "slides": [{"title": "T", "diagram": 3}]}));
    assert_eq!(found.len(), 1);
}

#[test]
fn hostile_diagrams_end_in_an_error() {
    let many: String = (0..5000)
        .map(|i| format!(" n{i} --> n{}\n", i + 1))
        .collect();
    assert_eq!(problems(&slide(&format!("flowchart LR\n{many}"))).len(), 1);
    let deep = format!("flowchart LR\n{}", " subgraph x\n".repeat(500));
    assert!(!problems(&slide(&deep)).is_empty());
    // A diagram counts towards the shapes of its slide.
    let limits = Limits {
        max_shapes_per_slide: 4,
        ..Limits::default()
    };
    let doc = slide(ORDER).to_string();
    assert!(check(doc.as_bytes(), &Assets::new(), &limits).is_err());
}

#[test]
fn small_text_is_pointed_out_once() {
    let long: String = (0..30)
        .map(|i| format!(" n{i}[Step {i}] --> n{}[Step {}]\n", i + 1, i + 1))
        .collect();
    let (out, _) = make(&slide(&format!("flowchart LR\n{long}")));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(
        out.warnings[0]
            .hint
            .as_deref()
            .unwrap()
            .contains("the other way")
    );
}

#[test]
fn what_a_layout_does_not_show_is_pointed_out() {
    for (layout, field) in [
        ("title", "diagram"),
        ("two_columns", "diagram"),
        ("closing", "numbers"),
        ("section", "table"),
    ] {
        let mut s = json!({"title": "T", "layout": layout, "left": "a", "right": "b"});
        s[field] = match field {
            "diagram" => json!(ORDER),
            "numbers" => json!([{"value": "1", "label": "a"}]),
            _ => json!({"rows": [["a", "b"]]}),
        };
        let (out, _) = make(&json!({"kheru": 1, "slides": [s]}));
        assert!(
            out.warnings
                .iter()
                .any(|w| w.path == format!("/slides/0/{field}") && w.message.contains("not shown")),
            "{layout}: {:?}",
            out.warnings
        );
    }
}

#[test]
fn plain_text_takes_the_colour_that_reads_on_its_area() {
    let low = |doc: &Value| {
        let (out, slides) = make(doc);
        let low = out
            .warnings
            .iter()
            .filter(|w| w.message.contains("contrast"));
        (low.count(), slides[0].clone())
    };
    let pie = "pie\n \"A\" : 50\n \"B\" : 25\n \"C\" : 15\n \"D\" : 10";
    let flow = "sankey-beta\n\nIncome,Rent,9\nIncome,Food,3\nIncome,Fun,1";
    for source in [pie, flow] {
        for theme in ["default", "midnight"] {
            let mut doc = slide(source);
            if theme != "default" {
                doc["theme"] = json!(theme);
            }
            assert_eq!(low(&doc).0, 0, "{theme}: {source}");
        }
    }
    // A colour the diagram asks for stays, and is pointed out.
    let own = slide("flowchart LR\n A[One]\n style A fill:#ffffff,color:#eeeeee");
    let (count, xml) = low(&own);
    assert_eq!(count, 1);
    assert!(xml.contains("EEEEEE"), "{xml}");
}

/// The ids of shapes by their text, and which ids each connector joins.
fn joins(xml: &str) -> Vec<[String; 2]> {
    let id_of = |text: &str| {
        let at = xml.find(&format!("<a:t>{text}</a:t>")).expect(text);
        let at = xml[..at].rfind("<p:cNvPr id=\"").unwrap() + 13;
        xml[at..].split('"').next().unwrap().to_owned()
    };
    let names = ["One", "Two", "Three", "Four"].map(|n| (n, id_of(n)));
    let end = |part: &str, tag: &str| {
        let at = part.find(tag).unwrap() + tag.len();
        let id = part[at..].split('"').next().unwrap();
        let name = names.iter().find(|(_, i)| i == id);
        name.map_or("?", |n| n.0).to_owned()
    };
    xml.split("<p:cxnSp>")
        .skip(1)
        .map(|p| [end(p, "<a:stCxn id=\""), end(p, "<a:endCxn id=\"")])
        .collect()
}

#[test]
fn two_diagrams_on_a_slide_keep_their_lines_apart() {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "content": [
        {"type": "diagram", "source": "flowchart LR\n A[One] --> B[Two]"},
        {"type": "diagram", "source": "flowchart LR\n A[Three] --> B[Four]"}]}]});
    let (_, slides) = make(&doc);
    assert_eq!(
        joins(&slides[0]),
        [["One", "Two"], ["Three", "Four"]].map(|p| p.map(str::to_owned))
    );
}

#[test]
fn named_colours_stay_also_when_the_theme_has_them() {
    // White is the paper of the theme, #e05252 one of Iteru's own series.
    let (out, slides) = make(&slide(
        "flowchart LR\n A[One]\n B[Two]\n style A fill:#ff8800,color:#ffffff\n style B fill:#e05252,color:#000",
    ));
    let xml = slides[0].to_uppercase();
    assert!(xml.contains("E05252") && xml.contains("FF8800"), "{xml}");
    let one = &xml[..xml.find("<A:T>ONE").unwrap()];
    assert!(
        one[one.len() - 400..].contains("SRGBCLR VAL=\"FFFFFF\""),
        "{one}"
    );
    assert!(out.warnings.iter().any(|w| w.message.contains("contrast")));
}

#[test]
fn links_follow_the_rules_for_all_links() {
    let source = "flowchart LR\n A[One]\n click A href \"https://example.org/\u{fc}^\" \"tip\"";
    let out = render(
        slide(source).to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap();
    let pkg = sound(&out.pptx);
    let links: Vec<&str> = pkg
        .rels("/ppt/slides/slide1.xml")
        .unwrap()
        .iter()
        .filter(|r| r.external)
        .map(|r| r.target.as_str())
        .collect();
    assert_eq!(links, ["https://example.org/%C3%BC%5E"]);
}

#[test]
fn a_theme_of_its_own_brings_its_background() {
    let (out, slides) = make(&slide(
        "%%{init: {\"theme\": \"dark\"}}%%\nflowchart LR\n A[One] -- yes --> B[Two]",
    ));
    assert!(slides[0].contains("name=\"Background "), "{}", slides[0]);
    assert!(
        !out.warnings
            .iter()
            .any(|w| w.message.contains("contrast of 1."))
    );
    let (_, slides) = make(&slide(ORDER));
    assert!(!slides[0].contains("name=\"Background "));
}

#[test]
fn many_diagrams_on_one_slide_end_early() {
    let one = json!({"type": "diagram", "source": "packet-beta\n0-31: \"a\"\n32-1500: \"b\""});
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "content": vec![one; 3000]}]});
    let started = std::time::Instant::now();
    let said = problems(&doc);
    assert!(
        said.iter()
            .any(|p| p.message.contains("more than 2000 shapes")),
        "{said:?}"
    );
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn a_diagram_can_be_turned_and_a_table_says_it_cannot() {
    let (out, slides) = make(&json!({"kheru": 1, "slides": [{"title": "T", "elements": [
        {"type": "diagram", "source": ORDER, "x": 50, "y": 150, "width": 400, "height": 200, "rotate": 10},
        {"type": "table", "rows": [["a"]], "x": 500, "y": 150, "width": 200, "rotate": 10}]}]}));
    // Every shape of the diagram is turned, the group itself is upright.
    assert!(
        slides[0].contains("<p:grpSpPr><a:xfrm><a:off")
            && slides[0].contains("<p:spPr><a:xfrm rot=\"600000\">"),
        "{}",
        slides[0]
    );
    assert!(
        out.warnings
            .iter()
            .any(|w| w.path.ends_with("/elements/1/rotate"))
    );
}

/// A line that holds on to a mirrored picture holds on to the side it meets.
#[test]
fn lines_hold_on_to_the_right_side_of_a_mirrored_picture() {
    let ridge = include_bytes!("../../../examples/ridge.jpg");
    let mut mirrored = ridge[..2].to_vec();
    mirrored.extend_from_slice(
        b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x02\0\0\0\0\0\0\0",
    );
    mirrored.extend_from_slice(&ridge[2..]);
    let end = |data: &[u8]| {
        let source = format!(
            "flowchart LR\n  A --> B@{{ img: \"data:image/jpeg;base64,{}\", w: 80 }}",
            encoded(data)
        );
        let doc = serde_json::json!({"kheru": 1, "slides": [{"title": "P", "diagram": source}]});
        let slide = make(&doc).1.remove(0);
        let at = slide.find("<a:endCxn").expect("an attached line");
        let tag = &slide[at..at + slide[at..].find("/>").unwrap()];
        tag[tag.find("idx=").unwrap()..].to_owned()
    };
    // The points of a rectangle count from the top to the left.
    assert_eq!(end(ridge), "idx=\"1\"");
    assert_eq!(end(&mirrored), "idx=\"3\"");
}

#[test]
fn pictures_in_a_diagram_are_shown_the_right_way_up() {
    use kheru_ooxml::image::solid_png;
    let png = format!(
        "data:image/png;base64,{}",
        encoded(&solid_png(40, 20, [9, 99, 9, 255]))
    );
    // The same photo as it is, and with a note that it lies on its side.
    let ridge = include_bytes!("../../../examples/ridge.jpg");
    let mut side = ridge[..2].to_vec();
    side.extend_from_slice(
        b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    );
    side.extend_from_slice(&ridge[2..]);
    let side = format!("data:image/jpeg;base64,{}", encoded(&side));
    let source = format!(
        "flowchart LR\n  A@{{ img: \"{png}\", label: \"One\", w: 80 }} --> B@{{ img: \"{png}\", label: \"Two\", w: 80 }} --> C@{{ img: \"{side}\", label: \"Three\", w: 60 }}"
    );
    let doc = serde_json::json!({"kheru": 1, "slides": [{"title": "Pictures", "diagram": source}]});
    let out = kheru::render(
        doc.to_string().as_bytes(),
        &kheru::Assets::new(),
        &kheru::Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let pkg = common::sound(&out.pptx);
    // The same picture is kept once.
    assert_eq!(
        pkg.names().filter(|n| n.starts_with("/ppt/media/")).count(),
        2
    );
    let slide = common::text(&pkg, "/ppt/slides/slide1.xml");
    assert_eq!(slide.matches("<p:pic>").count(), 3);
    assert_eq!(slide.matches("rot=\"5400000\"").count(), 1);
    // Lines hold on to pictures as to any node.
    assert!(slide.matches("<a:stCxn").count() >= 1 && slide.contains("<a:endCxn"));
}

fn encoded(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in data.chunks(3) {
        let bits = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() {
                char::from(LETTERS[(bits >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// Every mark of an end lies in the group of its node, and every line is
/// attached twice, at points the shapes have.
#[test]
fn lines_of_class_and_entity_diagrams_hold_on_to_their_boxes() {
    let class = "classDiagram
        A <|-- B
        A <|-- C
        C *-- D : part
        D --> E
        E ..|> F";
    let entity = "erDiagram
        A ||--o{ B : has
        B }|..|| C : is";
    for (source, lines, marks) in [(class, 5, 4), (entity, 2, 5)] {
        let (_, slides) = make(&slide(source));
        let xml = &slides[0];
        assert_eq!(xml.matches("<p:cxnSp>").count() - inner_lines(xml), lines);
        assert_eq!(xml.matches("<a:stCxn").count(), lines, "{xml}");
        assert_eq!(xml.matches("<a:endCxn").count(), lines);
        // Outlines of their own: the marks; boxes with more points have one
        // as well, with those points.
        let own: Vec<&str> = xml.split("<a:custGeom>").skip(1).collect();
        let boxes = own
            .iter()
            .filter(|s| s[..s.find("</a:custGeom>").unwrap()].contains("name=\"sx4\""))
            .count();
        let round =
            xml.matches(r#"prst="ellipse""#).count() + xml.matches(r#"prst="diamond""#).count();
        assert!(own.len() - boxes + round >= marks, "{}", own.len());
        for end in xml.split("Cxn id=\"").skip(1) {
            let (id, rest) = end.split_once("\" idx=\"").unwrap();
            let number: usize = rest[..rest.find('"').unwrap()].parse().unwrap();
            let shape = &xml[xml.find(&format!("<p:cNvPr id=\"{id}\"")).unwrap()..];
            let shape = &shape[..shape.find("</p:sp>").unwrap()];
            let points = shape.matches("<a:cxn ").count().max(4);
            assert!(number < points, "{number} of {points}");
        }
    }
}

/// Lines within a box, such as those between its rows.
fn inner_lines(xml: &str) -> usize {
    xml.split("<p:cxnSp>")
        .skip(1)
        .filter(|s| !s[..s.find("</p:cxnSp>").unwrap()].contains("Cxn id="))
        .count()
}

fn edit(file: &[u8], changes: Value) -> Result<Output, Vec<Problem>> {
    let mut assets = Assets::new();
    assets.insert("a.pptx".into(), file.to_vec());
    let doc = json!({"kheru": 1, "edit": "a.pptx", "changes": changes});
    render(doc.to_string().as_bytes(), &assets, &Limits::default()).map_err(|f| f.problems)
}

fn named(source: &str) -> Value {
    json!({"kheru": 1, "slides": [{"title": "T", "elements": [
        {"type": "diagram", "name": "Flow", "source": source,
         "x": 100, "y": 130, "width": 700, "height": 300}]}]})
}

#[test]
fn a_diagram_in_a_file_is_changed_by_its_source() {
    let (file, _) = make(&named(ORDER));
    let kept = kheru::diagrams(&file.pptx, &Limits::default()).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (
            kept[0].slide,
            kept[0].name.as_str(),
            kept[0].source.as_deref().unwrap()
        ),
        (1, "Flow", ORDER)
    );

    let out = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"Flow": {"replace": {"Pack": "Ship {{it}}", "nowhere": "x"}}}}]),
    )
    .unwrap();
    let pkg = sound(&out.pptx);
    let xml = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(xml.contains("Ship") && !xml.contains(">Pack<"));
    // The lines are attached to the new shapes, and no number is there twice.
    assert_eq!(xml.matches("<a:stCxn").count(), 3);
    let mut ids: Vec<&str> = xml
        .split("<p:cNvPr id=\"")
        .skip(1)
        .map(|s| &s[..s.find('"').unwrap()])
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
    // The old source is gone from the file.
    assert_eq!(pkg.names().filter(|n| n.contains("/tags/")).count(), 1);
    assert!(
        out.warnings
            .iter()
            .any(|w| w.path.ends_with("/replace/nowhere"))
    );

    // A new source, with braces of its own; and once more, what came out.
    let out = edit(
        &out.pptx,
        json!([{"slide": 1, "diagrams": {"Flow": "flowchart TB\n A{{Prepare}} --> B[Go]"}}]),
    )
    .unwrap();
    assert_eq!(
        kheru::diagrams(&out.pptx, &Limits::default()).unwrap()[0]
            .source
            .clone()
            .unwrap(),
        "flowchart TB\n A{{Prepare}} --> B[Go]"
    );
}

#[test]
fn what_was_typed_into_a_diagram_is_not_lost_in_silence() {
    let (file, _) = make(&named(ORDER));
    let typed = edit(
        &file.pptx,
        json!([{"slide": 1, "replace": {"Pack": "Wrap"}}]),
    )
    .unwrap();
    let out = edit(
        &typed.pptx,
        json!([{"slide": 1, "diagrams": {"Flow": {"replace": {"yes": "ja"}}}}]),
    )
    .unwrap();
    assert!(
        out.warnings
            .iter()
            .any(|w| w.message.contains("were changed in the file")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn other_shapes_take_a_diagram_only_with_a_whole_source() {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "elements": [
        {"type": "group", "name": "Old", "elements": [
            {"type": "shape", "x": 100, "y": 150, "width": 300, "height": 200},
            {"type": "shape", "x": 500, "y": 150, "width": 100, "height": 200}]}]}]});
    let (file, _) = make(&doc);
    assert!(
        kheru::diagrams(&file.pptx, &Limits::default())
            .unwrap()
            .is_empty()
    );
    let failed = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"Old": {"replace": {"a": "b"}}}}]),
    )
    .unwrap_err();
    assert!(failed[0].message.contains("does not hold the source"));
    let failed = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"New": ORDER}}]),
    )
    .unwrap_err();
    assert!(failed[0].message.contains("New"), "{failed:?}");
    let out = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"Old": ORDER}}]),
    )
    .unwrap();
    let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    assert!(xml.contains("In stock?"));
    // What is wrong with the notation is told with its place.
    let failed = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"Old": "flowchart LR\n A -->"}}]),
    )
    .unwrap_err();
    assert!(
        failed[0].path.starts_with("/changes/0/diagrams/Old"),
        "{failed:?}"
    );
}

#[test]
fn a_moved_effect_still_means_the_diagram() {
    let mut doc = named(ORDER);
    doc["slides"][0]["elements"][0]["animate"] = json!("fade");
    let (file, slides) = make(&doc);
    let target = |xml: &str| {
        let at = xml.find("<p:spTgt spid=\"").unwrap() + 15;
        xml[at..at + xml[at..].find('"').unwrap()].to_owned()
    };
    let out = edit(
        &file.pptx,
        json!([{"slide": 1, "diagrams": {"Flow": {"replace": {"Pack": "Ship"}}}}]),
    )
    .unwrap();
    let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    assert_eq!(target(&xml), target(&slides[0]));
    assert!(xml.contains(&format!("<p:cNvPr id=\"{}\" name=\"Flow\"", target(&xml))));
}
