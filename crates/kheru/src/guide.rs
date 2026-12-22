//! Help for who writes the JSON and cannot read all of the schema at once:
//! the schema of one part, and a small example of it that can be rendered.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

/// The names of parts: what has a schema and an example of its own.
macro_rules! parts {
    ($($name:literal),* $(,)?) => {
        /// The names that [`example`] knows.
        pub const NAMES: &[&str] = &[$($name),*];

        /// A small document that shows a part and can be rendered. Files it
        /// names have to be put beside it.
        pub fn example(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some(include_str!(concat!("samples/", $name, ".json"))),)*
                // Another word for the same.
                "image" => example("picture"),
                _ => None,
            }
        }
    };
}

parts![
    "presentation",
    "slide",
    "change",
    "data",
    "runs",
    "animation",
    "paragraph",
    "heading",
    "list",
    "enum",
    "text",
    "columns",
    "numbers",
    "cards",
    "timeline",
    "status",
    "team",
    "quote",
    "table",
    "chart",
    "diagram",
    "code",
    "equation",
    "picture",
    "icon",
    "video",
    "audio",
    "shape",
    "line",
    "curve",
    "polygon",
    "group",
];

/// Definitions that are parts of their own. Where another part names one,
/// it is only said where to look.
const OWN: &[(&str, &str, &str)] = &[
    ("Slide", "slide", "a slide"),
    ("Change", "change", "a change of a file"),
    (
        "Inline",
        "runs",
        "a piece of a paragraph: a string or an object with \"type\"",
    ),
    ("EffectParts", "animation", "how something moves"),
    ("ChartEl", "chart", "a chart, without \"type\""),
    ("TableEl", "table", "a table, without \"type\""),
    ("CodeEl", "code", "code, without \"type\""),
    ("DiagramEl", "diagram", "a diagram, without \"type\""),
    ("EquationEl", "equation", "a formula, without \"type\""),
];

/// The part that tells more about a type of the model.
pub(crate) fn part_of(name: &str) -> Option<&'static str> {
    OWN.iter().find(|(n, _, _)| *n == name).map(|(_, p, _)| *p)
}

/// What the parts are that are no element and no document: their schema only
/// leads to a definition, so it is said here.
const ABOUT: &[(&str, &str)] = &[
    (
        "slide",
        "A slide: what it is for (`layout`), its title, and what it holds, as shortcuts such as `bullets`, `chart` or `table`, or as a list of elements in `content`.",
    ),
    (
        "change",
        "A change to a presentation that exists: an entry of `changes` in a document that names the file with `edit`. It names a slide by its number and shapes by their names; inspecting the file (`inspect`) lists both.",
    ),
    (
        "data",
        "Data for a document that is written once and filled many times: `data` holds the values, `{{ name }}` in any string takes one, `let` calculates. `{\"type\": \"each\", \"in\": \"items\", \"as\": \"item\", \"content\": [...]}` repeats slides, rows or list entries, and `{\"type\": \"if\", \"test\": \"...\", \"content\": [...], \"else\": [...]}` keeps or leaves out.",
    ),
    (
        "runs",
        "A piece of a line of text: a string, or an object with \"type\" for what looks different, a link or a formula.",
    ),
    (
        "animation",
        "How an element comes, stands out, moves or leaves when the slide is presented: the object that `animate` and `build` take. The name of the effect alone, such as \"fade\", is enough for the common case.",
    ),
];

fn kind_of(element: &Value) -> Option<&str> {
    element["properties"]["type"]["const"].as_str()
}

/// The JSON Schema of one part, such as `slide` or `chart`, with what it
/// needs of others. What is a part of its own is only named, so that the
/// answer stays short.
pub fn schema_of(name: &str) -> Option<Value> {
    let name = if name == "image" { "picture" } else { name };
    let mut whole = crate::schema();
    let Value::Object(mut defs) = whole["$defs"].take() else {
        return None;
    };
    let mut root = if name == "data" {
        let words = ["data", "let", "components"];
        let of = whole["properties"].as_object_mut()?;
        of.retain(|key, _| words.contains(&key.as_str()));
        json!({ "type": "object", "properties": std::mem::take(of) })
    } else if name == "presentation" {
        let body = whole.as_object_mut()?;
        body.remove("$defs");
        Value::Object(std::mem::take(body))
    } else if let Some((def, _, _)) = OWN
        .iter()
        .find(|(def, part, _)| *part == name && !def.ends_with("El"))
    {
        json!({ "$ref": format!("#/$defs/{def}") })
    } else {
        let all = defs.get_mut("Element")?["oneOf"].as_array_mut()?;
        let at = all.iter().position(|e| kind_of(e) == Some(name))?;
        all.swap_remove(at)
    };
    let kinds = crate::model::ELEMENT_KINDS;
    defs.insert(
        "Element".into(),
        json!({
            "description": "An element; the part named like its type describes it.",
            "type": "object",
            "properties": {"type": {"enum": kinds}},
            "required": ["type"],
        }),
    );
    for (def, part, what) in OWN {
        if *part != name || def.ends_with("El") {
            defs.insert(
                (*def).into(),
                json!({ "description": format!("{what}; see the part `{part}`") }),
            );
        }
    }
    if name != "icon" {
        defs.insert(
            "Icon".into(),
            json!({ "description": "The name of an icon, such as \"check\", \"truck\" or \"shield\"; the part `icon` lists them all", "type": "string" }),
        );
    }
    // Every element can move, and the list of ways is long.
    if name != "animation" {
        let others = defs.values_mut().filter_map(|d| d.get_mut("properties"));
        for properties in others.chain(root.get_mut("properties")) {
            if let Some(build) = properties.get_mut("build") {
                *build = json!({ "description": "An effect such as \"fade\" that lets the body come step by step; see the part `animation`" });
            }
            if let Some(animate) = properties.get_mut("animate") {
                *animate = json!({ "description": "An effect such as \"fade\"; see the part `animation`" });
            }
        }
    }
    // What it names, and what that names in turn.
    let mut needed = BTreeSet::new();
    let mut look = vec![&root];
    while let Some(v) = look.pop() {
        match v {
            Value::Object(map) => {
                let named = map.get("$ref").and_then(Value::as_str);
                if let Some(def) = named.and_then(|r| r.strip_prefix("#/$defs/"))
                    && needed.insert(def.to_owned())
                {
                    look.extend(defs.get(def));
                }
                look.extend(map.values());
            }
            Value::Array(list) => look.extend(list),
            _ => {}
        }
    }
    let defs: Map<String, Value> = defs
        .into_iter()
        .filter(|(def, _)| needed.contains(def))
        .collect();
    if let Some((_, about)) = ABOUT.iter().find(|(part, _)| *part == name) {
        root["description"] = json!(about);
    }
    root["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    root["$defs"] = Value::Object(defs);
    Some(root)
}

/// What to say about a name that is none.
pub fn unknown(name: &str) -> String {
    let near = crate::decode::closest(name, NAMES.iter().copied())
        .map(|c| format!("did you mean \"{c}\"? "))
        .unwrap_or_default();
    format!(
        "there is no \"{name}\" ({near}there are {})",
        NAMES.join(", ")
    )
}
