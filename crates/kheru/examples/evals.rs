//! Looks at what a model made of the tasks in `evals/tasks.json`:
//! `cargo run --example evals -- <directory>` expects `<id>.pptx` for each.

use kheru_ooxml::Limits;
use kheru_ooxml::opc::Package;
use serde_json::Value;

/// What is wrong with the presentation made for a task.
pub fn look(task: &Value, pptx: &[u8]) -> Vec<String> {
    let limits = Limits::default();
    let file = match Package::read(pptx, &limits) {
        Ok(file) => file,
        Err(e) => return vec![format!("the file cannot be read: {e}")],
    };
    let names = |start: &str| -> Vec<&str> {
        file.names()
            .filter(|n| n.starts_with(start) && n.ends_with(".xml"))
            .collect()
    };
    let slides = names("/ppt/slides/slide");
    let notes = names("/ppt/notesSlides/notesSlide");
    let charts = names("/ppt/charts/chart");
    let (mut text, mut kinds) = (String::new(), Vec::new());
    for name in slides.iter().chain(&notes).chain(&charts) {
        let root = match file.xml(name, &limits) {
            Ok(root) => root,
            Err(e) => return vec![format!("{name} cannot be read: {e}")],
        };
        root.walk(&mut |e| {
            match e.local() {
                "t" | "v" => text.push_str(&e.text().to_lowercase()),
                "p" | "pt" => text.push('\n'),
                _ => {}
            }
            kinds.push(e.local().to_owned());
        });
    }
    let holds = |what: &str| {
        let count = |kind: &str| kinds.iter().filter(|k| *k == kind).count();
        match what {
            "charts" => charts.len(),
            "notes" => notes.len(),
            "tables" => count("tbl"),
            "lines" => count("cxnSp"),
            "pictures" => count("pic"),
            "formulas" => count("oMath"),
            "effects" => count("timing"),
            other => panic!("tasks.json asks for \"{other}\", which nobody counts"),
        }
    };

    let mut wrong = Vec::new();
    let number = |v: &Value| v.as_u64().expect("a number") as usize;
    let (least, most) = (number(&task["slides"][0]), number(&task["slides"][1]));
    if !(least..=most).contains(&slides.len()) {
        wrong.push(format!(
            "{} slides instead of {least} to {most}",
            slides.len()
        ));
    }
    let list = |key: &str| -> Vec<String> {
        let all = task[key].as_array().into_iter().flatten();
        all.map(|w| w.as_str().expect("a word").to_owned())
            .collect()
    };
    for word in list("words") {
        if !text.contains(&word.to_lowercase()) {
            wrong.push(format!("\"{word}\" is missing"));
        }
    }
    for word in list("not_words") {
        if text.contains(&word.to_lowercase()) {
            wrong.push(format!("\"{word}\" should be gone"));
        }
    }
    for (what, least) in task["holds"].as_object().into_iter().flatten() {
        let (there, least) = (holds(what), number(least));
        if there < least {
            wrong.push(format!("{there} {what} instead of at least {least}"));
        }
    }
    for what in list("not_holds") {
        if holds(&what) > 0 {
            wrong.push(format!("there should be no {what}"));
        }
    }
    wrong
}

#[allow(dead_code)] // The tests use only `look`.
fn main() {
    let Some(dir) = std::env::args_os().nth(1) else {
        eprintln!("which directory holds the presentations?");
        std::process::exit(2);
    };
    let tasks = include_str!("../../../evals/tasks.json");
    let tasks: Value = serde_json::from_str(tasks).expect("tasks.json is valid");
    let mut failed = false;
    for task in tasks["tasks"].as_array().expect("a list of tasks") {
        let id = task["id"].as_str().expect("an id");
        let path = std::path::Path::new(&dir).join(format!("{id}.pptx"));
        let wrong = match std::fs::read(&path) {
            Ok(data) => look(task, &data),
            Err(e) => vec![e.to_string()],
        };
        failed |= !wrong.is_empty();
        println!(
            "{id}: {}",
            if wrong.is_empty() {
                "fine".into()
            } else {
                wrong.join("; ")
            }
        );
    }
    std::process::exit(i32::from(failed));
}
