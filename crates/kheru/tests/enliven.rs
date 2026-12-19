//! Effects for what a slide of a file holds already.

mod common;
use common::{sound, text};
use kheru::{Assets, Failure, Output, render};
use serde_json::{Value, json};

fn elements() -> Vec<(&'static str, Value)> {
    vec![
        (
            "Words",
            json!({"type": "text", "x": 60, "y": 120, "width": 300, "height": 120,
                   "content": ["One thing", "And another", "The last"]}),
        ),
        (
            "Box",
            json!({"type": "shape", "x": 400, "y": 120, "width": 100, "height": 60, "fill": "accent1", "content": "Box"}),
        ),
        (
            "Way",
            json!({"type": "line", "from": [400, 300], "to": [600, 300], "alt": "A way"}),
        ),
        (
            "Sales",
            json!({"type": "chart", "kind": "column", "x": 60, "y": 300, "width": 300, "height": 180, "alt": "Sales",
                   "categories": ["A", "B", "C"], "series": [{"name": "S", "values": [1, 2, 3]}, {"name": "T", "values": [2, 3, 4]}]}),
        ),
        (
            "Both",
            json!({"type": "group", "alt": "Two", "elements": [
                {"type": "shape", "name": "Inner", "x": 620, "y": 120, "width": 50, "height": 50, "fill": "accent2"},
                {"type": "shape", "x": 680, "y": 120, "width": 50, "height": 50, "fill": "accent3"}]}),
        ),
    ]
}

/// A slide with these effects from the beginning.
fn deck(effects: &Value, build: Option<&Value>) -> Value {
    let mut all = Vec::new();
    for (name, mut e) in elements() {
        e["name"] = json!(name);
        if let Some(a) = effects.get(name) {
            e["animate"] = a.clone();
        }
        all.push(e);
    }
    let mut slide = json!({"layout": "title_only", "title": "T", "elements": all});
    if let Some(b) = build {
        slide["build"] = b.clone();
    }
    json!({"kheru": 1, "slides": [slide]})
}

fn make(doc: &Value, files: &Assets) -> Result<Output, Failure> {
    render(doc.to_string().as_bytes(), files, &Default::default())
}

/// Changes a deck, and gives the slide as it is then.
fn change(before: &[u8], change: Value) -> Result<(String, Vec<u8>, Vec<String>), Vec<String>> {
    let files = Assets::from([("a.pptx".to_owned(), before.to_vec())]);
    let mut change = change;
    change["slide"] = json!(1);
    let doc = json!({"kheru": 1, "edit": "a.pptx", "changes": [change]});
    let said = |p: &[kheru::Problem]| p.iter().map(ToString::to_string).collect::<Vec<_>>();
    match make(&doc, &files) {
        Ok(out) => {
            let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
            Ok((xml, out.pptx, said(&out.warnings)))
        }
        Err(f) => Err(said(&f.problems)),
    }
}

/// The timeline, without what the prefixes mean.
fn timing(xml: &str) -> String {
    let from = xml.find("<p:timing").unwrap_or_else(|| panic!("{xml}"));
    let mut rest = &xml[from..xml.find("</p:timing>").unwrap()];
    let mut out = String::new();
    while let Some(at) = rest.find(" xmlns:") {
        out.push_str(&rest[..at]);
        let value = at + rest[at..].find('"').unwrap() + 1;
        rest = &rest[value + rest[value..].find('"').unwrap() + 1..];
    }
    out + rest
}

/// What a slide gets afterwards is what it would have had from the start.
#[test]
fn effects_are_the_same_as_on_a_new_slide() {
    let plain = make(&deck(&json!({}), None), &Assets::new()).unwrap().pptx;
    for effects in [
        json!({"Box": "fade"}),
        json!({"Words": {"effect": "wipe", "by": "paragraph"}, "Box": [{"effect": "fade", "start": "after"}, "grow", "fly_out"]}),
        json!({"Words": {"effect": "fade", "text": "word"}, "Way": {"effect": "line_color", "color": "#FF0000"}}),
        json!({"Sales": {"effect": "wipe", "by": "series"}, "Both": {"effect": "zoom", "start": "with"}}),
        json!({"Sales": {"effect": "fade", "by": "category_point", "axes": false}, "Box": {"effect": "fade", "order": -1}}),
        json!({"Words": {"effect": "fade", "on": "Box"}, "Both": {"effect": "spin", "on": "Box"}}),
        json!({"Box": {"effect": "fill_color", "color": "accent4"}, "Words": {"effect": "fade", "start": "after"}}),
        json!({"Both": {"effect": "move", "path": "M 0 0 L 96 50"}}),
    ] {
        let want = make(&deck(&effects, None), &Assets::new())
            .unwrap_or_else(|f| panic!("{effects}: {f}"));
        let want = text(&sound(&want.pptx), "/ppt/slides/slide1.xml");
        let (xml, _, warnings) = change(&plain, json!({"animate": effects})).unwrap();
        assert_eq!(timing(&xml), timing(&want), "{effects}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    for build in [json!("fade"), json!({"effect": "wipe", "by": "whole"})] {
        let want = make(&deck(&json!({"Box": "zoom"}), Some(&build)), &Assets::new()).unwrap();
        let want = text(&sound(&want.pptx), "/ppt/slides/slide1.xml");
        let asked = json!({"animate": {"Box": "zoom"}, "build": build});
        let (xml, ..) = change(&plain, asked).unwrap();
        assert_eq!(timing(&xml), timing(&want), "{build}");
    }
}

#[test]
fn new_effects_play_behind_those_that_are_there() {
    let first = json!({"Words": {"effect": "fade", "by": "paragraph"}, "Both": {"effect": "spin", "on": "Box"}});
    let before = make(&deck(&first, None), &Assets::new()).unwrap().pptx;
    let asked = json!({"animate": {"Sales": {"effect": "wipe", "start": "after"}, "Way": {"effect": "fade", "on": "Box"}}});
    let (xml, after, warnings) = change(&before, asked).unwrap();
    assert!(
        warnings.len() == 1 && warnings[0].contains("play first"),
        "{warnings:?}"
    );
    let t = timing(&xml);
    assert_eq!(t.matches("\"mainSeq\"").count(), 1);
    assert_eq!(t.matches("\"interactiveSeq\"").count(), 2);
    assert_eq!(t.matches("<p:bldLst>").count(), 1);
    assert!(
        t.find("<p:bldP").unwrap() < t.find("<p:bldGraphic").unwrap(),
        "{t}"
    );
    // Every step has a number of its own.
    let mut ids: Vec<&str> = t
        .split("<p:cTn id=\"")
        .skip(1)
        .map(|s| &s[..s.find('"').unwrap()])
        .collect();
    let all = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all);
    // Three paragraphs and the chart, each with a click, in one sequence.
    let main = &t[t.find("\"mainSeq\"").unwrap()..t.find("<p:prevCondLst>").unwrap()];
    assert_eq!(
        main.matches("nodeType=\"clickEffect\"").count(),
        4,
        "{main}"
    );

    // What moves already is not given a second order; `still` makes room.
    let wrong = change(&after, json!({"animate": {"Sales": "fade"}})).unwrap_err();
    assert!(wrong[0].contains("has effects already"), "{wrong:?}");
    let (xml, ..) = change(&after, json!({"still": true, "animate": {"Sales": "fade"}})).unwrap();
    assert_eq!(timing(&xml).matches("nodeType=\"clickEffect\"").count(), 1);
    // A slide that is built up leaves alone what plays already.
    let (xml, ..) = change(&after, json!({"build": "fade"})).unwrap();
    let t = timing(&xml);
    let words = t.split("<p:bldP ").count() - 1;
    assert_eq!(words, 2, "the words and the box: {t}");
}

#[test]
fn what_cannot_be_animated_is_told() {
    let plain = make(&deck(&json!({}), None), &Assets::new()).unwrap().pptx;
    for (asked, word) in [
        (json!({"Boxx": "fade"}), "did you mean \"Box\""),
        (json!({"Inner": "fade"}), "lies in a group"),
        (
            json!({"Box": {"effect": "fade", "on": "Nobody"}}),
            "is named \"Nobody\"",
        ),
        (json!({"Box": "explode"}), "explode"),
    ] {
        let said = change(&plain, json!({"animate": asked})).unwrap_err();
        assert!(said[0].contains(word), "{said:?}");
        assert!(said[0].starts_with("/changes/0/animate/"), "{said:?}");
    }
    let (.., warnings) = change(&plain, json!({"animate": {"Both": "bold"}})).unwrap();
    assert!(
        warnings[0].contains("nothing \"bold\" could change"),
        "{warnings:?}"
    );
}

/// A chart may say that it has any number of points, and a slide may have any
/// number of shapes.
#[test]
fn what_a_slide_says_of_its_size_costs_little() {
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "elements": [
        {"type": "shape", "name": "Box", "x": 50, "y": 150, "width": 90, "height": 60},
        {"type": "chart", "name": "C", "kind": "column", "alt": "x", "categories": ["a"],
         "series": [{"values": [1]}], "x": 200, "y": 150, "width": 400, "height": 300}]}]});
    let made = make(&doc, &Assets::new()).unwrap_or_else(|f| panic!("{f}"));
    let mut file = sound(&made.pptx);
    let part = "/ppt/charts/chart1.xml";
    let xml = text(&file, part);
    let (from, to) = (
        xml.find("<c:ser>").unwrap(),
        xml.find("</c:ser>").unwrap() + 8,
    );
    let one = xml[from..to].replace("<c:ptCount val=\"1\"/>", "<c:ptCount val=\"4000000000\"/>");
    let many = format!("{}{}{}", &xml[..from], one.repeat(300), &xml[to..]);
    file.get_mut(part).unwrap().data = many.into_bytes();
    let slide = "/ppt/slides/slide1.xml";
    let mut xml = text(&file, slide);
    let more: String = (0..20_000)
        .map(|i| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"Shape number {i}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>", i + 1000))
        .collect();
    xml.insert_str(xml.find("</p:spTree>").unwrap(), &more);
    file.get_mut(slide).unwrap().data = xml.into_bytes();
    let file = file.write().unwrap();

    let start = std::time::Instant::now();
    change(&file, json!({"animate": {"Box": "fade"}})).unwrap_or_else(|p| panic!("{p:?}"));
    let told = change(&file, json!({"animate": {"C": "fade"}})).unwrap_err();
    assert!(told[0].contains("points to count"), "{told:?}");
    let wrong: serde_json::Map<String, Value> = (0..400)
        .map(|i| (format!("Shape numbr {i}"), json!("fade")))
        .collect();
    assert!(change(&file, json!({"animate": wrong})).is_err());
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
