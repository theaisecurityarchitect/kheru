//! Help for models that write presentations: examples, schemas of one part,
//! messages that say what there is, and tasks to try them with.

use std::collections::HashSet;
use std::process::Command;

use kheru::{Assets, Limits, check, guide, render};
use serde_json::Value;

#[path = "../examples/evals.rs"]
mod evals;

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kheru"))
        .args(args)
        .output()
        .unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

fn assets() -> Assets {
    let mut assets = Assets::new();
    let mut put = |name: &str, data: &[u8]| assets.insert(name.into(), data.to_vec());
    put("hall.jpg", include_bytes!("../../../examples/ridge.jpg"));
    put("tour.mp4", include_bytes!("../../../examples/colours.mp4"));
    put(
        "greeting.mp3",
        include_bytes!("../../../examples/chime.mp3"),
    );
    let report = include_bytes!("../../../evals/report.json");
    let report = render(report, &Assets::new(), &Limits::default()).unwrap();
    put("report.pptx", &report.pptx);
    assets
}

#[test]
fn every_part_has_an_example_without_fault() {
    let assets = assets();
    let (code, list, _) = run(&["example"]);
    assert_eq!(code, Some(0));
    assert_eq!(list.lines().collect::<Vec<_>>(), guide::NAMES);
    for name in guide::NAMES {
        let (code, text, said) = run(&["example", name]);
        assert_eq!(code, Some(0), "{said}");
        assert!(text.len() < 2000, "{name}");
        let out = render(text.as_bytes(), &assets, &Limits::default())
            .unwrap_or_else(|f| panic!("{name}: {f}"));
        assert_eq!((out.warnings, out.advice), (vec![], vec![]), "{name}");
    }
    // None of the elements is left out.
    for kind in kheru::model::ELEMENT_KINDS {
        let known = *kind == "image" || guide::NAMES.contains(kind);
        assert!(known && guide::example(kind).is_some(), "{kind}");
        assert!(guide::schema_of(kind).is_some(), "{kind}");
    }
}

#[test]
fn the_schema_of_a_part_is_whole_and_short() {
    for name in guide::NAMES.iter().filter(|n| **n != "data") {
        let (code, text, said) = run(&["schema", name]);
        assert_eq!((code, said.as_str()), (Some(0), ""), "{name}");
        assert!(text.len() < 25_000, "{name}: {}", text.len());
        let schema: Value = serde_json::from_str(&text).unwrap();
        let named: HashSet<&str> = text
            .split("\"#/$defs/")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap())
            .collect();
        // Everything it names is in it, and nothing else.
        let defs = schema["$defs"].as_object().unwrap();
        assert_eq!(
            defs.keys().map(String::as_str).collect::<HashSet<_>>(),
            named
        );
        // Where it sends to, there is something.
        for rest in text.split("`kheru schema ").skip(1) {
            let part = rest.split('`').next().unwrap();
            assert!(
                part == "<type>" || guide::schema_of(part).is_some(),
                "{part}"
            );
        }
    }
}

#[test]
fn a_wrong_name_is_told_with_those_there_are() {
    for command in ["schema", "example"] {
        let (code, out, said) = run(&[command, "chrat"]);
        assert_eq!((code, out.as_str()), (Some(2), ""));
        assert!(said.contains("did you mean \"chart\"?"), "{said}");
        assert!(
            said.contains("slide, change") && said.lines().count() == 1,
            "{said}"
        );
    }
    let json = br#"{"kheru": 1, "slides": [{"title": "T", "content": [{"type": "grafik"}, {"type": "chart", "chart": "bar"}]}]}"#;
    let said = check(json, &Assets::new(), &Limits::default())
        .unwrap_err()
        .to_string();
    assert!(
        said.contains("\"grafik\" is not a type of element (one of: paragraph"),
        "{said}"
    );
    assert!(
        said.contains("not a property of a chart (one of: kind, title"),
        "{said}"
    );
}

/// The tasks for models can be done, and the checks tell when they are not.
#[test]
fn the_tasks_can_be_done() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/");
    let read = |name: &str| std::fs::read(format!("{dir}{name}")).unwrap();
    let tasks: Value = serde_json::from_slice(&read("tasks.json")).unwrap();
    let assets = assets();
    let empty = br#"{"kheru": 1, "slides": [{"title": "T"}]}"#;
    let empty = render(empty, &assets, &Limits::default()).unwrap().pptx;
    for task in tasks["tasks"].as_array().unwrap() {
        let id = task["id"].as_str().unwrap();
        let out = render(
            &read(&format!("answers/{id}.json")),
            &assets,
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{id}: {f}"));
        assert_eq!(out.warnings, vec![], "{id}");
        assert_eq!(evals::look(task, &out.pptx), Vec::<String>::new(), "{id}");
        assert!(!evals::look(task, &empty).is_empty(), "{id}");
        if id == "change" {
            assert!(!evals::look(task, &assets["report.pptx"]).is_empty());
        }
    }
    // The broken file says at once what to write instead.
    let said = check(&read("broken.json"), &assets, &Limits::default())
        .unwrap_err()
        .to_string();
    for hint in [
        "\"title\"?",
        "one of: kind",
        "one of: name, values",
        "heading, list",
    ] {
        assert!(said.contains(hint), "{hint}: {said}");
    }
}
