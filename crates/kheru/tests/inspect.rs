//! What a file is said to hold can be used in changes, and has an end.

mod common;

use std::process::Command;

use common::{sound, text};
use kheru::{Assets, Limits, inspect, render};
use serde_json::{Value, json};

fn assets() -> Assets {
    let mut assets = Assets::new();
    for (name, data) in [
        (
            "hills.png",
            &include_bytes!("../../../examples/hills.png")[..],
        ),
        ("plant.svg", include_bytes!("../../../examples/plant.svg")),
        ("ridge.jpg", include_bytes!("../../../examples/ridge.jpg")),
        (
            "colours.jpg",
            include_bytes!("../../../examples/colours.jpg"),
        ),
    ] {
        assets.insert(name.into(), data.to_vec());
    }
    assets
}

fn made(json: &str) -> Vec<u8> {
    render(json.as_bytes(), &assets(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn seen(pptx: &[u8]) -> Value {
    inspect(pptx, &Limits::default()).unwrap_or_else(|f| panic!("{f}"))
}

const DECK: &str = r##"{"kheru": 1, "slides": [
    {"layout": "title", "title": "Report", "subtitle": "For the board"},
    {"title": "Growth", "notes": "Say why.", "hidden": true, "chart": {"kind": "column", "title": "Sales",
      "categories": ["Q1", "Q2"], "series": [{"name": "2025", "values": [1, 2]}, {"name": "2026", "values": [2, 3]}]}},
    {"title": "Costs", "table": {"name": "Costs", "header": [["What", "Sum"]], "rows": [["Rent", "12"], ["Tools", "3"]]}},
    {"title": "Path", "diagram": {"source": "flowchart LR\n A[Plan] --> B[Build]", "name": "Way"}},
    {"title": "Bridge", "chart": {"kind": "waterfall", "alt": "x", "categories": ["a", "b", "c"], "series": [{"values": [5, -2, 1]}]}},
    {"title": "Look", "elements": [
      {"type": "picture", "src": "hills.png", "alt": "Hills", "name": "View", "x": 60, "y": 150, "width": 200, "height": 100},
      {"type": "group", "name": "Pair", "elements": [
        {"type": "shape", "shape": "rounded", "name": "Left box", "content": "Inside", "x": 400, "y": 200, "width": 120, "height": 60},
        {"type": "shape", "shape": "rounded", "name": "Right box", "content": "Too", "x": 560, "y": 200, "width": 120, "height": 60}]},
      {"type": "line", "from": [60, 400], "to": [300, 400], "name": "Rule"}]}
]}"##;

fn shape<'a>(seen: &'a Value, slide: usize, name: &str) -> &'a Value {
    let shapes = seen["slides"][slide - 1]["shapes"].as_array().unwrap();
    let found = shapes.iter().find(|s| s["name"] == name);
    found.unwrap_or_else(|| panic!("no {name} in {shapes:?}"))
}

#[test]
fn slides_and_shapes_are_listed() {
    let seen = seen(&made(DECK));
    assert_eq!(seen["size"], json!({"width": 960.0, "height": 540.0}));
    let layouts = seen["layouts"].as_array().unwrap();
    assert!(layouts.contains(&seen["slides"][0]["layout"]));
    let slides = seen["slides"].as_array().unwrap();
    let titles: Vec<_> = slides.iter().map(|s| (&s["slide"], &s["title"])).collect();
    assert_eq!(titles[0], (&json!(1), &json!("Report")));
    assert_eq!(titles[5], (&json!(6), &json!("Look")));
    assert_eq!(
        (&slides[1]["hidden"], &slides[1]["notes"]),
        (&json!(true), &json!("Say why."))
    );
    assert_eq!(
        (&slides[0]["hidden"], &slides[0]["notes"]),
        (&Value::Null, &Value::Null)
    );
    let roles: Vec<_> = slides[0]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["role"])
        .collect();
    assert_eq!(roles, ["title", "subtitle"]);

    let of = |slide: usize, kind: &str| {
        let shapes = slides[slide - 1]["shapes"].as_array().unwrap();
        shapes.iter().find(|s| s["kind"] == kind).unwrap().clone()
    };
    let chart = of(2, "chart");
    assert_eq!(chart["series"], json!(["2025", "2026"]));
    assert_eq!(
        (&chart["categories"], &chart["text"]),
        (&json!(2), &json!("Sales"))
    );
    assert_eq!(
        (&chart["change"], &chart["fixed"]),
        (&json!("charts"), &Value::Null)
    );
    assert_eq!(of(5, "chart")["fixed"], true);
    let table = shape(&seen, 3, "Costs");
    assert_eq!((&table["rows"], &table["columns"]), (&json!(3), &json!(2)));
    assert_eq!(table["text"], "What Sum Rent 12 Tools 3");
    let way = shape(&seen, 4, "Way");
    assert_eq!(
        (&way["kind"], &way["change"]),
        (&json!("diagram"), &json!("diagrams"))
    );
    assert_eq!(way["source"], "flowchart LR A[Plan] --> B[Build]");
    let view = shape(&seen, 6, "View");
    assert_eq!(
        (&view["change"], &view["alt"]),
        (&json!("pictures"), &json!("Hills"))
    );
    assert_eq!(shape(&seen, 6, "Pair")["kind"], "group");
    let left = shape(&seen, 6, "Left box");
    assert_eq!(
        (&left["group"], &left["text"]),
        (&json!("Pair"), &json!("Inside"))
    );
    assert_eq!(shape(&seen, 6, "Rule")["change"], Value::Null);
}

/// The word and the name that are listed for a shape are what a change takes.
#[test]
fn what_is_listed_can_be_changed() {
    let mut decks = vec![made(DECK)];
    for example in [
        include_str!("../../../examples/gallery.json"),
        include_str!("../../../examples/business-figures.json"),
        include_str!("../../../examples/diagrams.json"),
    ] {
        decks.push(made(example));
    }
    let mut tried = 0;
    for deck in decks {
        let mut changes = Vec::new();
        for slide in seen(&deck)["slides"].as_array().unwrap() {
            let mut change = json!({"slide": slide["slide"]});
            for shape in slide["shapes"].as_array().unwrap() {
                let Some(word) = shape["change"].as_str() else {
                    continue;
                };
                let new = match word {
                    "texts" => json!("New"),
                    "pictures" => json!({"src": "hills.png", "alt": "New"}),
                    "charts" | "tables" => json!({"alt": "New"}),
                    _ => json!({"alt": "New"}),
                };
                change[word][shape["name"].as_str().unwrap()] = new;
                tried += 1;
            }
            changes.push(change);
        }
        let json = json!({"kheru": 1, "edit": "file.pptx", "changes": changes}).to_string();
        let mut assets = assets();
        assets.insert("file.pptx".into(), deck);
        let out =
            render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
        sound(&out.pptx);
    }
    assert!(tried > 100, "{tried}");
}

#[test]
fn what_is_listed_of_a_file_has_an_end() {
    // Very many shapes, texts without end, names nobody writes.
    let one = |n: usize| {
        format!(
            r#"{{"type": "shape", "shape": "rect", "name": "Box {n}", "content": "{}", "x": 10, "y": 10, "width": 50, "height": 50}}"#,
            "𝒜".repeat(130)
        )
    };
    let shapes: Vec<String> = (0..310).map(one).collect();
    let slide = format!(r#"{{"title": "Many", "elements": [{}]}}"#, shapes.join(","));
    let deck = format!(
        r#"{{"kheru": 1, "slides": [{}]}}"#,
        vec![slide; 8].join(",")
    );
    let mut pkg = sound(&made(&deck));
    let part = "/ppt/slides/slide1.xml";
    let kind = pkg.get(part).unwrap().content_type.clone();
    let new = text(&pkg, part)
        .replacen(
            r#"name="Box 0""#,
            &format!(r#"name="{}""#, "n".repeat(5000)),
            1,
        )
        .replacen(r#"name="Box 1""#, "name=\"Box\u{202E} 1\"", 1);
    pkg.put_xml(part, &kind, new).unwrap();
    let seen = seen(&pkg.write().unwrap());
    let first = &seen["slides"][0];
    let shapes = first["shapes"].as_array().unwrap();
    assert_eq!((shapes.len(), &first["more_shapes"]), (300, &json!(12)));
    assert_eq!(shapes[1]["name"].as_str().unwrap().len(), 255);
    assert_eq!(shapes[1]["change"], Value::Null);
    // A name stays as it is, or no change would find the shape.
    assert_eq!(shapes[2]["name"], "Box\u{202E} 1");
    let text = shapes[2]["text"].as_str().unwrap();
    assert!(
        text.ends_with("...") && text.chars().count() <= 123,
        "{text}"
    );
    let size = seen.to_string().len();
    assert!(size < 2 << 20, "{size}");
    // Later slides are still there, with how much was left out.
    let last = &seen["slides"][7];
    assert_eq!(
        (&last["slide"], &last["more_shapes"]),
        (&json!(8), &json!(312))
    );
}

#[test]
fn what_cannot_be_read_is_told() {
    let said = |file: &[u8], limits: &Limits| inspect(file, limits).unwrap_err().to_string();
    let limits = Limits::default();
    let text = said(b"no presentation", &limits);
    assert!(text.contains("the file is not a presentation"), "{text}");
    let deck = made(DECK);
    let short = Limits {
        max_time: Some(std::time::Duration::ZERO),
        ..Limits::default()
    };
    assert!(said(&deck, &short).contains("too long"));
}

#[test]
fn the_program_prints_the_list() {
    let dir = std::env::temp_dir().join(format!("kheru-inspect-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.pptx");
    std::fs::write(&file, made(DECK)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kheru"))
        .arg("inspect")
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    let list: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(list, seen(&made(DECK)));
}

/// A file that is changed by hand in one part.
fn patched(deck: &[u8], part: &str, change: impl Fn(String) -> String) -> Vec<u8> {
    let mut pkg = sound(deck);
    let kind = pkg.get(part).unwrap().content_type.clone();
    let new = change(text(&pkg, part));
    pkg.put_xml(part, &kind, new).unwrap();
    pkg.write().unwrap()
}

fn changed(deck: Vec<u8>, change: Value) -> Result<Vec<u8>, String> {
    let json = json!({"kheru": 1, "edit": "file.pptx", "changes": [change]}).to_string();
    let mut assets = assets();
    assets.insert("file.pptx".into(), deck);
    let out = render(json.as_bytes(), &assets, &Limits::default());
    out.map(|o| o.pptx).map_err(|f| f.to_string())
}

const CHART: &str = "/ppt/charts/chart1.xml";

fn chart(kind: &str, rest: &str) -> Vec<u8> {
    made(&format!(
        r#"{{"kheru": 1, "slides": [{{"title": "T", "chart": {{"kind": "{kind}", "alt": "x", "title": "Old", "name": "C", {rest}}}}}]}}"#
    ))
}

#[test]
fn series_stand_in_the_order_a_change_gives_them() {
    let deck = chart(
        "column",
        r#""categories": ["a", "b"], "series": [{"name": "First", "values": [1, 2]}, {"name": "Second", "values": [3, 4]}]"#,
    );
    let turned = patched(&deck, CHART, |x| {
        x.replace(r#"<c:order val="0"/>"#, "<c:order val=\"7\"/>")
    });
    let seen_first = seen(&turned);
    assert_eq!(
        shape(&seen_first, 1, "C")["series"],
        json!(["Second", "First"])
    );
    // The first one given is the first one listed.
    let change =
        json!({"slide": 1, "charts": {"C": {"alt": "x", "series": [{"name": "Renamed"}, {}]}}});
    let after = seen(&changed(turned, change).unwrap());
    assert_eq!(shape(&after, 1, "C")["series"], json!(["Renamed", "First"]));
    // All series are there, or a change would drop the others.
    let many: Vec<String> = (0..25)
        .map(|i| format!(r#"{{"name": "S{i}", "values": [1]}}"#))
        .collect();
    let deck = chart(
        "line",
        &format!(r#""categories": ["a"], "series": [{}]"#, many.join(",")),
    );
    assert_eq!(
        shape(&seen(&deck), 1, "C")["series"]
            .as_array()
            .unwrap()
            .len(),
        25
    );
}

#[test]
fn what_is_fixed_keeps_its_data_and_gets_a_title() {
    let plain = chart(
        "column",
        r#""categories": ["a"], "series": [{"name": "S", "values": [1]}]"#,
    );
    let pivot = patched(&plain, CHART, |x| {
        let at = x.find("<c:chart>").unwrap();
        format!(
            r#"{}<c:pivotSource><c:name>P</c:name><c:fmtId val="0"/></c:pivotSource>{}"#,
            &x[..at],
            &x[at..]
        )
    });
    let histogram = chart(
        "histogram",
        r#""series": [{"values": [1, 2, 2, 3, 3, 3, 4, 9]}]"#,
    );
    let waterfall = chart(
        "waterfall",
        r#""categories": ["a", "b"], "series": [{"values": [5, -2]}]"#,
    );
    for deck in [pivot, histogram, waterfall] {
        assert_eq!(shape(&seen(&deck), 1, "C")["fixed"], true);
        let data = json!({"slide": 1, "charts": {"C": {"series": [{"values": [7]}]}}});
        changed(deck.clone(), data).unwrap_err();
        let title = json!({"slide": 1, "charts": {"C": {"title": "New", "alt": "y"}}});
        let after = seen(&changed(deck, title).unwrap());
        assert_eq!(shape(&after, 1, "C")["text"], "New");
    }
    let tree = r#""tree": [{"name": "A", "children": [{"name": "B", "value": 2}]}, {"name": "D", "value": 1}]"#;
    let seen = seen(&chart("sunburst", tree));
    let sunburst = shape(&seen, 1, "C");
    assert_eq!(
        (&sunburst["tree"], &sunburst["change"]),
        (&json!(true), &json!("charts"))
    );
}

#[test]
fn a_title_is_found_and_only_offered_if_it_takes_text() {
    let slide = "/ppt/slides/slide1.xml";
    let one = r#"{"type": "shape", "shape": "rect", "content": "x", "x": 10, "y": 10, "width": 50, "height": 50}"#;
    let deck = made(&format!(
        r#"{{"kheru": 1, "slides": [{{"title": "Last of all", "elements": [{}]}}]}}"#,
        vec![one; 310].join(",")
    ));
    // The title moved behind everything else.
    let last = patched(&deck, slide, |x| {
        let from = x.find("<p:sp>").unwrap();
        let to = x.find("</p:sp>").unwrap() + "</p:sp>".len();
        let title = x[from..to].to_owned();
        assert!(title.contains("Last of all"));
        x.replacen(&title, "", 1)
            .replacen("</p:spTree>", &format!("{title}</p:spTree>"), 1)
    });
    let list = seen(&last);
    assert_eq!(list["slides"][0]["title"], "Last of all");
    let without = patched(&deck, slide, |x| {
        let from = x.find("<p:txBody>").unwrap();
        let to = x.find("</p:txBody>").unwrap() + "</p:txBody>".len();
        format!("{}{}", &x[..from], &x[to..])
    });
    let list = seen(&without);
    let title = &list["slides"][0]["shapes"][0];
    assert_eq!(
        (&title["role"], &title["change"]),
        (&Value::Null, &Value::Null)
    );
}

/// Groups that share one long part cost its reading once.
#[test]
fn groups_with_the_same_tags_cost_little() {
    let deck = made(
        r#"{"kheru": 1, "slides": [{"title": "T", "diagram": {"source": "flowchart LR\n A --> B", "name": "D", "alt": "x"}}]}"#,
    );
    let long = patched(&deck, "/ppt/tags/tag1.xml", |x| {
        let more = r#"<p:tag name="a" val="b"/>"#.repeat(60_000);
        x.replacen("<p:tag ", &format!("{more}<p:tag "), 1)
    });
    let many = patched(&long, "/ppt/slides/slide1.xml", |x| {
        let id = x
            .split("<p:tags r:id=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let group = format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="900" name="G"/><p:cNvGrpSpPr/><p:nvPr><p:custDataLst><p:tags r:id="{id}"/></p:custDataLst></p:nvPr></p:nvGrpSpPr><p:grpSpPr/></p:grpSp>"#
        );
        x.replacen(
            "</p:spTree>",
            &format!("{}</p:spTree>", group.repeat(290)),
            1,
        )
    });
    let begun = std::time::Instant::now();
    let list = seen(&many);
    assert_eq!(shape(&list, 1, "G")["kind"], "diagram");
    assert_eq!(
        kheru::diagrams(&many, &Limits::default()).unwrap().len(),
        291
    );
    assert!(begun.elapsed().as_secs() < 30, "{:?}", begun.elapsed());
}
