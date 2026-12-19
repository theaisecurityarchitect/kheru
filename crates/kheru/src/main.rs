//! The command line: `kheru render`, `kheru check`, `kheru expand`,
//! `kheru schema`.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use kheru::{Assets, Limits, Problem};

const USAGE: &str = "\
Kheru writes PowerPoint presentations from JSON.

Usage:
  kheru render <in.json> -o <out.pptx> [--data <data.json>] [--assets <dir>] [--strict]
  kheru check  <in.json> [--data <data.json>] [--assets <dir>] [--strict]
  kheru expand <in.json> [--data <data.json>]
  kheru schema

<in.json> may be - to read from standard input. Pictures, the template and
the file to change that are named in the JSON are looked up in --assets, or next to the JSON file; with
standard input only in --assets. Every file below that directory can end up
in the presentation if the JSON names it, so hand over a directory that
holds nothing else. --data names a JSON object whose values are laid over
the \"data\" of the document; expand prints the document with the data
filled in. A problem found while filling names its place in the document
as written, any other its place in the filled document. --strict
treats warnings as errors. Problems are printed one per line as
\"/path/in/json: what is wrong (how to fix it)\".

Exit codes: 0 fine, 1 the presentation has problems, 2 wrong usage or a
file could not be read or written.
";

struct Args {
    command: String,
    input: Option<String>,
    output: Option<PathBuf>,
    assets: Option<PathBuf>,
    data: Option<PathBuf>,
    strict: bool,
}

fn args() -> Result<Args, String> {
    // Arguments that are not text are an error, not a crash.
    let mut all = Vec::new();
    for arg in std::env::args_os().skip(1) {
        all.push(
            arg.into_string()
                .map_err(|_| "an argument is not valid text")?,
        );
    }
    let mut it = all.into_iter();
    let command = it.next().ok_or("no command given")?;
    let mut out = Args {
        command,
        input: None,
        output: None,
        assets: None,
        data: None,
        strict: false,
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => out.output = Some(it.next().ok_or("-o needs a file name")?.into()),
            "--assets" => out.assets = Some(it.next().ok_or("--assets needs a directory")?.into()),
            "--data" => out.data = Some(it.next().ok_or("--data needs a file name")?.into()),
            "--strict" => out.strict = true,
            a if a.starts_with('-') && a != "-" => return Err(format!("unknown option {a}")),
            _ if out.input.is_none() => out.input = Some(arg),
            _ => return Err(format!("unexpected argument {arg}")),
        }
    }
    Ok(out)
}

/// Reads at most `max` bytes.
fn read_bounded(mut from: impl Read, max: u64, what: &str) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    from.by_ref()
        .take(max + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("{what}: {e}"))?;
    if data.len() as u64 > max {
        return Err(format!("{what} has more than {max} bytes"));
    }
    Ok(data)
}

/// The names of files the JSON refers to.
///
/// `clips` takes the names of sounds and films, which may be larger.
fn wanted(value: &serde_json::Value, depth: usize, out: &mut Vec<String>, clips: &mut Vec<String>) {
    if depth > 200 || out.len() > 10_000 {
        return;
    }
    match value {
        serde_json::Value::Array(items) => {
            items.iter().for_each(|v| wanted(v, depth + 1, out, clips))
        }
        serde_json::Value::Object(map) => {
            let plays = matches!(
                map.get("type").and_then(|t| t.as_str()),
                Some("video" | "audio")
            );
            for (key, v) in map {
                match v {
                    serde_json::Value::String(s) if plays && key == "src" => {
                        if !s.starts_with("data:") {
                            out.push(s.clone());
                            clips.push(s.clone());
                        }
                    }
                    // New pictures for shapes of a file: shape name to file name.
                    serde_json::Value::Object(pictures) if key == "pictures" => {
                        for picture in pictures.values() {
                            match picture.as_str() {
                                Some(src) if !src.starts_with("data:") => out.push(src.to_owned()),
                                Some(_) => {}
                                // An object with "src" and "alt".
                                None => wanted(picture, depth + 1, out, clips),
                            }
                        }
                    }
                    serde_json::Value::String(s)
                        if matches!(
                            key.as_str(),
                            "src"
                                | "poster"
                                | "fallback"
                                | "background_picture"
                                | "template"
                                | "edit"
                        ) =>
                    {
                        if !s.starts_with("data:") {
                            out.push(s.clone());
                        }
                    }
                    _ => wanted(v, depth + 1, out, clips),
                }
            }
        }
        _ => {}
    }
}

/// Reads the files the JSON names from the directory. Names that would
/// leave the directory are not read: they stay missing and are reported
/// like any other missing file.
fn load_assets(value: &serde_json::Value, dir: &Path, limits: &Limits) -> Assets {
    let mut assets = Assets::new();
    let Ok(root) = dir.canonicalize() else {
        return assets;
    };
    let (mut names, mut clips) = (Vec::new(), Vec::new());
    wanted(value, 0, &mut names, &mut clips);
    let templates: Vec<String> = ["template", "edit"]
        .iter()
        .filter_map(|key| value.get(key).and_then(|t| t.as_str()))
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    let mut total = 0u64;
    for name in names {
        let rel = Path::new(&name);
        if name.len() > 1024 || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        // A link inside the directory may point outside of it.
        let Ok(full) = root.join(rel).canonicalize() else {
            continue;
        };
        if !full.starts_with(&root) || !full.is_file() {
            continue;
        }
        let Ok(file) = fs::File::open(&full) else {
            continue;
        };
        // A template may be as large as an archive may be, a film larger
        // than a picture.
        let is_template = templates.contains(&name);
        let most = if is_template {
            limits.package.max_archive_bytes
        } else if clips.contains(&name) {
            limits.max_clip_bytes
        } else {
            limits.max_picture_bytes
        };
        let Ok(data) = read_bounded(file, most, &name) else {
            continue;
        };
        // Pictures are counted together; a template has its own limit.
        if !is_template {
            total += data.len() as u64;
            if total > limits.max_media_bytes {
                eprintln!(
                    "kheru: the pictures, sounds and films are larger together than {} bytes; \"{}\" and what follows were not read",
                    limits.max_media_bytes,
                    one_line(&name)
                );
                break;
            }
        }
        assets.insert(name, data);
    }
    assets
}

/// A problem as one line that is safe to show: text from the JSON may
/// carry line ends and characters that steer a terminal.
fn one_line(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(600)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.chars().nth(600).is_some() {
        out.push_str("...");
    }
    out
}

fn print(kind: &str, problems: &[Problem]) {
    let mut err = std::io::stderr().lock();
    for p in problems {
        let _ = writeln!(err, "{kind}: {}", one_line(&p.to_string()));
    }
}

fn run() -> Result<bool, String> {
    let args = args()?;
    let limits = Limits::default();
    match args.command.as_str() {
        "schema" => {
            let text = serde_json::to_string_pretty(&kheru::schema()).map_err(|e| e.to_string())?;
            // A closed pipe, as in "kheru schema | head", is not a failure.
            let _ = writeln!(std::io::stdout().lock(), "{text}");
            Ok(true)
        }
        "render" | "check" | "expand" => {
            let input = args.input.ok_or("no input file given")?;
            let max = limits.max_input_bytes as u64;
            let (json, base) = if input == "-" {
                (
                    read_bounded(std::io::stdin().lock(), max, "standard input")?,
                    None,
                )
            } else {
                let file = fs::File::open(&input).map_err(|e| format!("{input}: {e}"))?;
                let dir = Path::new(&input)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty());
                (
                    read_bounded(file, max, &input)?,
                    Some(dir.map_or_else(|| PathBuf::from("."), Path::to_path_buf)),
                )
            };
            let data: Option<serde_json::Value> = match &args.data {
                Some(path) => {
                    let name = path.display().to_string();
                    let file = fs::File::open(path).map_err(|e| format!("{name}: {e}"))?;
                    let bytes = read_bounded(file, max, &name)?;
                    Some(serde_json::from_slice(&bytes).map_err(|e| format!("{name}: {e}"))?)
                }
                None => None,
            };
            let data = data.as_ref();
            if args.command == "expand" {
                return match kheru::expand(&json, data, &limits) {
                    Ok(filled) => {
                        let text =
                            serde_json::to_string_pretty(&filled).map_err(|e| e.to_string())?;
                        let _ = writeln!(std::io::stdout().lock(), "{text}");
                        Ok(true)
                    }
                    Err(f) => {
                        print("error", &f.problems);
                        Ok(false)
                    }
                };
            }
            // The files a document names may come from its data, so they
            // are looked for in the document with the data filled in. JSON
            // from standard input has no place of its own: files are only
            // read from a directory that was named.
            let dir = args.assets.clone().or(base);
            let files = |filled: &serde_json::Value| match &dir {
                Some(dir) => load_assets(filled, dir, &limits),
                None => Assets::new(),
            };
            if args.command == "check" {
                return match kheru::check_looking_up(&json, data, &files, &limits) {
                    Ok(warnings) => {
                        print("warning", &warnings);
                        Ok(warnings.is_empty() || !args.strict)
                    }
                    Err(f) => {
                        print("error", &f.problems);
                        Ok(false)
                    }
                };
            }
            let output = args.output.ok_or("render needs -o <out.pptx>")?;
            match kheru::render_looking_up(&json, data, &files, &limits) {
                Ok(out) => {
                    print("warning", &out.warnings);
                    if args.strict && !out.warnings.is_empty() {
                        return Ok(false);
                    }
                    fs::write(&output, &out.pptx)
                        .map_err(|e| format!("{}: {e}", output.display()))?;
                    eprintln!(
                        "{}: {} slides, {} bytes",
                        output.display(),
                        out.slides,
                        out.pptx.len()
                    );
                    Ok(true)
                }
                Err(f) => {
                    print("error", &f.problems);
                    Ok(false)
                }
            }
        }
        "help" | "--help" | "-h" => {
            let _ = write!(std::io::stdout().lock(), "{USAGE}");
            Ok(true)
        }
        other => Err(format!("unknown command {other}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "kheru: {}\n\n{USAGE}",
                one_line(&message)
            );
            ExitCode::from(2)
        }
    }
}
