//! The templates that come with Kheru: each renders as it is, without its
//! optional parts, and in another language.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, render_with_data};
use serde_json::{Value, json};

const TEMPLATES: &[(&str, &str, usize, &[&str])] = &[
    (
        "pitch",
        include_str!("../../../templates/pitch.json"),
        11,
        &["traction", "revenue", "market", "roadmap", "team", "quote"],
    ),
    (
        "report",
        include_str!("../../../templates/report.json"),
        10,
        &["figures", "outlook", "next_steps", "contact"],
    ),
    (
        "project-status",
        include_str!("../../../templates/project-status.json"),
        8,
        &[
            "headline",
            "figures",
            "milestones",
            "trend",
            "budget",
            "risks",
            "decisions",
        ],
    ),
    (
        "training",
        include_str!("../../../templates/training.json"),
        16,
        &[
            "subtitle",
            "duration",
            "goals",
            "takeaways",
            "resources",
            "contact",
        ],
    ),
    (
        "company",
        include_str!("../../../templates/company.json"),
        9,
        &[
            "claim", "facts", "history", "offer", "markets", "quote", "team",
        ],
    ),
];

fn make(json: &str, data: Option<&Value>) -> kheru::Output {
    render_with_data(json.as_bytes(), data, &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
}

fn slides(pptx: &[u8]) -> String {
    let pkg = sound(pptx);
    (1..)
        .map(|n| format!("/ppt/slides/slide{n}.xml"))
        .take_while(|name| pkg.contains(name))
        .map(|name| text(&pkg, &name))
        .collect()
}

#[test]
fn the_templates_render_with_their_example_data() {
    for (name, json, count, _) in TEMPLATES {
        let out = make(json, None);
        assert_eq!(out.warnings, Vec::new(), "{name}");
        assert_eq!(out.slides, *count, "{name}");
        assert!(!slides(&out.pptx).contains("{{"), "{name}");
    }
}

#[test]
fn optional_parts_can_be_left_out() {
    for (name, json, count, optional) in TEMPLATES {
        // All of them at once, and each one alone.
        let all: serde_json::Map<String, Value> = optional
            .iter()
            .map(|k| ((*k).to_owned(), Value::Null))
            .collect();
        let out = make(json, Some(&Value::Object(all)));
        assert_eq!(out.warnings, Vec::new(), "{name}");
        assert!(out.slides < *count, "{name}");
        for part in *optional {
            let out = make(json, Some(&json!({ *part: null })));
            assert_eq!(out.warnings, Vec::new(), "{name} without {part}");
            assert!(out.slides <= *count, "{name} without {part}");
        }
    }
}

#[test]
fn language_and_fixed_words_come_from_the_data() {
    let (_, pitch, _, _) = TEMPLATES[0];
    let data = json!({"lang": "de", "labels": {"problem": "Das Problem", "thanks": "Vielen Dank"}});
    let out = make(pitch, Some(&data));
    let all = slides(&out.pptx);
    assert!(all.contains("Das Problem") && all.contains("Vielen Dank"));
    assert!(all.contains("Dezember 2026") && !all.contains("December 2026"));
    // A label that is not given keeps its English word.
    assert!(all.contains("Roadmap"));
    // Every fixed word of every template can be replaced: with all labels
    // given, none of the defaults is left.
    for (name, json, _, _) in TEMPLATES {
        let mut labels = serde_json::Map::new();
        let mut defaults = Vec::new();
        let mut rest = *json;
        while let Some(at) = rest.find("{{ labels.") {
            let tail = &rest[at + 10..];
            let key: String = tail
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let quoted = &tail[tail.find("default:").expect("a default") + 8..];
            let quote = if quoted.starts_with('\'') {
                "'"
            } else {
                "\\\""
            };
            let inner = &quoted[quote.len()..];
            defaults.push(inner[..inner.find(quote).expect("a closed default")].to_owned());
            labels.insert(key, json!("XXXX"));
            rest = tail;
        }
        assert!(labels.len() >= 5, "{name}");
        let out = make(json, Some(&json!({"labels": labels})));
        let all = slides(&out.pptx);
        // A word the example data holds as well may stay: that is data.
        let example = &json[..json.find("\n  \"slides\"").expect("slides")];
        for word in defaults {
            if example.contains(&format!("\"{word}\"")) {
                continue;
            }
            assert!(
                !all.contains(&format!(">{word}<")),
                "{name}: {word} is still there"
            );
        }
        assert!(all.contains("XXXX"), "{name}");
    }
}

#[test]
fn a_report_takes_sections_of_every_kind() {
    let (_, report, _, _) = TEMPLATES[1];
    let data = json!({"sections": [
        {"title": "Only text", "points": ["One", "Two"]},
        {"title": "A chart alone", "chart": {"kind": "bar", "categories": ["A", "B"],
            "series": [{"name": "S", "values": [1, 2]}]}},
        {"title": "A chart with text", "points": ["Look"], "chart": {"kind": "area",
            "categories": ["A", "B"], "series": [{"name": "S", "values": [1, 2]}], "unit": "t", "format": "0"}},
        {"title": "A table without a total", "table": {"header": ["A", "B"], "rows": [["1", "2"]]}}
    ]});
    let out = make(report, Some(&data));
    assert_eq!(out.warnings, Vec::new());
    // Title, contents, summary, figures, four sections, outlook, next steps, closing.
    assert_eq!(out.slides, 11);
}
