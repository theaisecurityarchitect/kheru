//! The command line: `kheru render`, `kheru check`, `kheru schema`.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use kheru::{Assets, Limits, Problem};

const USAGE: &str = "\
Kheru writes PowerPoint presentations from JSON.

Usage:
  kheru render <in.json> -o <out.pptx> [--assets <dir>] [--strict]
  kheru check  <in.json> [--assets <dir>] [--strict]
  kheru schema

<in.json> may be - to read from standard input. Pictures named in the JSON
are looked up in --assets, or next to the JSON file. --strict treats
warnings as errors. Problems are printed one per line as
\"/path/in/json: what is wrong (how to fix it)\".

Exit codes: 0 fine, 1 the presentation has problems, 2 wrong usage or a
file could not be read or written.
";

struct Args {
    command: String,
    input: Option<String>,
    output: Option<PathBuf>,
    assets: Option<PathBuf>,
    strict: bool,
}

fn args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let command = it.next().ok_or("no command given")?;
    let mut out = Args {
        command,
        input: None,
        output: None,
        assets: None,
        strict: false,
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => out.output = Some(it.next().ok_or("-o needs a file name")?.into()),
            "--assets" => out.assets = Some(it.next().ok_or("--assets needs a directory")?.into()),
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
fn wanted(value: &serde_json::Value, depth: usize, out: &mut Vec<String>) {
    if depth > 200 || out.len() > 10_000 {
        return;
    }
    match value {
        serde_json::Value::Array(items) => items.iter().for_each(|v| wanted(v, depth + 1, out)),
        serde_json::Value::Object(map) => {
            for (key, v) in map {
                match v {
                    serde_json::Value::String(s)
                        if matches!(key.as_str(), "src" | "background_picture" | "template") =>
                    {
                        if !s.starts_with("data:") {
                            out.push(s.clone());
                        }
                    }
                    _ => wanted(v, depth + 1, out),
                }
            }
        }
        _ => {}
    }
}

/// Reads the files the JSON names from the directory. Names that would
/// leave the directory are not read: they stay missing and are reported
/// like any other missing file.
fn load_assets(json: &[u8], dir: &Path, limits: &Limits) -> Assets {
    let mut assets = Assets::new();
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(json) else {
        return assets;
    };
    let Ok(root) = dir.canonicalize() else {
        return assets;
    };
    let mut names = Vec::new();
    wanted(&value, 0, &mut names);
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
        let Ok(data) = read_bounded(
            file,
            limits
                .max_picture_bytes
                .max(limits.package.max_archive_bytes),
            &name,
        ) else {
            continue;
        };
        total += data.len() as u64;
        if total > limits.max_media_bytes {
            break;
        }
        assets.insert(name, data);
    }
    assets
}

fn print(kind: &str, problems: &[Problem]) {
    let mut err = std::io::stderr().lock();
    for p in problems {
        let _ = writeln!(err, "{kind}: {p}");
    }
}

fn run() -> Result<bool, String> {
    let args = args()?;
    let limits = Limits::default();
    match args.command.as_str() {
        "schema" => {
            let text = serde_json::to_string_pretty(&kheru::schema()).map_err(|e| e.to_string())?;
            println!("{text}");
            Ok(true)
        }
        "render" | "check" => {
            let input = args.input.ok_or("no input file given")?;
            let max = limits.max_input_bytes as u64;
            let (json, base) = if input == "-" {
                (
                    read_bounded(std::io::stdin().lock(), max, "standard input")?,
                    PathBuf::from("."),
                )
            } else {
                let file = fs::File::open(&input).map_err(|e| format!("{input}: {e}"))?;
                let dir = Path::new(&input)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty());
                (
                    read_bounded(file, max, &input)?,
                    dir.map_or_else(|| PathBuf::from("."), Path::to_path_buf),
                )
            };
            let assets = load_assets(&json, args.assets.as_deref().unwrap_or(&base), &limits);
            if args.command == "check" {
                return match kheru::check(&json, &assets, &limits) {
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
            match kheru::render(&json, &assets, &limits) {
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
            print!("{USAGE}");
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
            eprintln!("kheru: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
