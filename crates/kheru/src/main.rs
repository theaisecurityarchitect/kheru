//! The command line: `kheru render`, `kheru check`, `kheru expand`,
//! `kheru view`, `kheru inspect`, `kheru schema`, `kheru example`.

mod fontbook;

use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use kheru::{Assets, Limits, Problem};

const USAGE: &str = "\
Kheru writes PowerPoint presentations from JSON.

Usage:
  kheru render <in.json> -o <out.pptx> [--data <data.json>] [--assets <dir>] [--password-file <file>] [--strict]
  kheru render <in.json> -o <out.png> [--slides 1,3-5] [--width <pixels>] [--sheet <columns>] [--fonts <dir>|none] [and the options above]
  kheru view   <in.pptx> -o <out.png> [--slides 1,3-5] [--width <pixels>] [--sheet <columns>] [--fonts <dir>|none] [--password-file <file>]
  kheru inspect <in.pptx> [--password-file <file>]
  kheru diagrams <in.pptx> [--password-file <file>]
  kheru check  <in.json> [--data <data.json>] [--assets <dir>] [--password-file <file>] [--strict]
  kheru expand <in.json> [--data <data.json>]
  kheru schema [<part>]
  kheru example <part>

<in.json> may be - to read from standard input. Pictures, the template and
the file to change that are named in the JSON are looked up in --assets, or next to the JSON file; with
standard input only in --assets. Every file below that directory can end up
in the presentation if the JSON names it, so hand over a directory that
holds nothing else. --data names a JSON object whose values are laid over
the \"data\" of the document; expand prints the document with the data
filled in. --password-file names a file with a password on its only line:
render encrypts the presentation with it, and a template or a file to change
that is encrypted is opened with it. A problem found while filling names its place in the document
as written, any other its place in the filled document. --strict
treats warnings as errors. An output never replaces a file that was read.

inspect prints what a presentation holds that changes can name, as JSON: its
slides by number, with their titles, and their shapes by name, with kind and
the beginning of their text.

diagrams prints the diagrams of a presentation as JSON, so that they can be
changed: the slide, the name of the shape, and the source of those Kheru
drew or the boxes of a SmartArt graphic.

schema prints the JSON Schema of the format; that of one part, such as
slide, chart or table, is much shorter. example prints a small document
that shows the part. Without a name, example lists the parts.

With an output that ends in .png, render draws the slides as pictures; view
does the same with a presentation that is there already. Several slides
become out-1.png, out-2.png and so on; --sheet puts them on one picture.
--width is the width of a slide, 1600 pixels if it is not given and 640 on a
sheet. Text is set in the fonts of this computer, with --fonts in those of a
directory; --fonts none uses Liberation Sans alone, so that the pictures are
the same on every computer. What does not look as in PowerPoint is told as a note, which is no
warning. Pictures are never encrypted. Problems are printed one per line as
\"/path/in/json: what is wrong (how to fix it)\". Lines that begin with
\"advice\" say what would make the slides better; they are no warnings.

Exit codes: 0 fine, 1 the presentation has problems, 2 wrong usage or a
file could not be read or written.
";

/// The boxes of a SmartArt graphic as a change takes them.
fn boxes(tree: &[kheru::model::BoxNode]) -> serde_json::Value {
    tree.iter()
        .map(|b| {
            if b.children.is_empty() && b.assistant.is_none() {
                return b.name.as_str().into();
            }
            let mut one = serde_json::json!({"name": b.name});
            if !b.children.is_empty() {
                one["children"] = boxes(&b.children);
            }
            if let Some(a) = b.assistant {
                one["assistant"] = a.into();
            }
            one
        })
        .collect()
}

struct Args {
    command: String,
    input: Option<String>,
    output: Option<PathBuf>,
    assets: Option<PathBuf>,
    data: Option<PathBuf>,
    password: Option<PathBuf>,
    strict: bool,
    slides: Vec<usize>,
    width: Option<usize>,
    sheet: Option<usize>,
    fonts: Option<fontbook::Source>,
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
        password: None,
        strict: false,
        slides: Vec::new(),
        width: None,
        sheet: None,
        fonts: None,
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => out.output = Some(it.next().ok_or("-o needs a file name")?.into()),
            "--assets" => out.assets = Some(it.next().ok_or("--assets needs a directory")?.into()),
            "--data" => out.data = Some(it.next().ok_or("--data needs a file name")?.into()),
            "--password-file" => {
                out.password = Some(it.next().ok_or("--password-file needs a file name")?.into());
            }
            "--strict" => out.strict = true,
            "--slides" => {
                out.slides = slide_list(&it.next().ok_or("--slides needs numbers, as in 1,3-5")?)?;
            }
            "--width" => {
                let n = it.next().ok_or("--width needs a number of pixels")?;
                out.width = Some(n.parse().map_err(|_| "--width needs a number of pixels")?);
            }
            "--fonts" => {
                let text = it.next().ok_or("--fonts needs a directory or \"none\"")?;
                out.fonts = Some(fontbook::Source::of(&text));
            }
            "--sheet" => {
                let n = it.next().ok_or("--sheet needs a number of columns")?;
                let n: usize = n.parse().map_err(|_| "--sheet needs a number of columns")?;
                if !(1..=50).contains(&n) {
                    return Err("--sheet takes 1 to 50 columns".into());
                }
                out.sheet = Some(n);
            }
            a if a.starts_with('-') && a != "-" => return Err(format!("unknown option {a}")),
            _ if out.input.is_none() => out.input = Some(arg),
            _ => return Err(format!("unexpected argument {arg}")),
        }
    }
    Ok(out)
}

/// Reads numbers of slides such as "1,3-5".
fn slide_list(text: &str) -> Result<Vec<usize>, String> {
    let bad = || format!("\"{text}\" does not name slides; write them as in 1,3-5");
    let mut out = Vec::new();
    for part in text.split(',') {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let number = |s: &str| s.trim().parse::<usize>().map_err(|_| bad());
        let (a, b) = (number(a)?, number(b)?);
        if a == 0 || b < a || b - a >= 10_000 || out.len() >= 10_000 {
            return Err(bad());
        }
        out.extend(a..=b);
    }
    // A slide that is named twice is drawn once.
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(*n));
    Ok(out)
}

/// Whether the output is to be pictures.
fn is_picture(output: &Path) -> bool {
    output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// Says no to an output that would replace a file that was read.
fn keep(output: &Path, used: &[PathBuf]) -> Result<(), String> {
    let Ok(full) = output.canonicalize() else {
        // There is no such file yet.
        return Ok(());
    };
    if used
        .iter()
        .any(|u| u.canonicalize().is_ok_and(|u| u == full))
    {
        return Err(format!(
            "{} is one of the files that were read; choose another name for the output",
            output.display()
        ));
    }
    Ok(())
}

/// Draws the slides of a presentation into PNG files. `used` are the files
/// that were read for it.
fn draw(pptx: &[u8], output: &Path, args: &Pictures, used: &[PathBuf]) -> Result<(), String> {
    let limits = kheru_view::Limits::default();
    let numbers = if args.slides.is_empty() {
        (1..=kheru_view::count(pptx, &limits)?).collect()
    } else {
        args.slides.clone()
    };
    let count = numbers.len();
    if count == 0 {
        return Err("the presentation has no slides".into());
    }
    let stem = output
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let one = count == 1 || args.sheet.is_some();
    let name = |number: usize| {
        if one {
            output.to_path_buf()
        } else {
            output.with_file_name(format!("{stem}-{number}.png"))
        }
    };
    for number in &numbers {
        keep(&name(*number), used)?;
    }
    let options = kheru_view::Options {
        width: args
            .width
            .unwrap_or(if args.sheet.is_some() { 640 } else { 1600 }),
        slides: numbers,
    };
    let write = |path: &Path, picture: &kheru_view::Picture| {
        fs::write(path, picture.png()?).map_err(|e| format!("{}: {e}", path.display()))
    };
    let tell = |picture: &kheru_view::Picture| {
        for note in &picture.notes {
            eprintln!("note: slide {}: {}", picture.number, one_line(note));
        }
    };
    let needs = match args.fonts {
        fontbook::Source::None => kheru_view::FontNeeds::default(),
        _ => kheru_view::font_needs(pptx, &limits)?,
    };
    let fonts = fontbook::gather(&args.fonts, &needs)?;
    let draw_each = |each: &mut dyn FnMut(kheru_view::Picture) -> Result<(), String>| {
        let work = || kheru_view::draw_each(pptx, &options, &limits, each);
        match &fonts {
            Some(book) => book.with(work),
            None => work(),
        }
    };
    if let Some(columns) = args.sheet {
        let mut sheet = kheru_view::Sheet::new(count, columns);
        draw_each(&mut |picture| {
            tell(&picture);
            sheet.add(&picture)
        })?;
        let sheet = sheet.done().ok_or("there is nothing to draw")?;
        write(output, &sheet)?;
        eprintln!("{}: {count} slides on one picture", output.display());
        return Ok(());
    }
    draw_each(&mut |picture| {
        tell(&picture);
        write(&name(picture.number), &picture)
    })?;
    eprintln!(
        "{}: {count} slides drawn",
        if count == 1 {
            output.display().to_string()
        } else {
            output
                .with_file_name(format!("{stem}-*.png"))
                .display()
                .to_string()
        }
    );
    Ok(())
}

/// What is drawn of a presentation.
struct Pictures {
    slides: Vec<usize>,
    width: Option<usize>,
    sheet: Option<usize>,
    fonts: fontbook::Source,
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

/// Reads a password from a file, where other users of the computer do not
/// see it as they would see an argument. A line end after it does not count,
/// nor does the mark some editors put at the beginning of a file.
fn read_password(path: &Path) -> Result<String, String> {
    let name = path.display().to_string();
    let file = fs::File::open(path).map_err(|e| format!("{name}: {e}"))?;
    let bytes = read_bounded(file, 4096, &name)?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{name} is not text in UTF-8"))?;
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains(char::is_control) {
        return Err(format!(
            "{name} has to hold the password alone, on one line and without control characters"
        ));
    }
    if !(1..=office_lock::MAX_PASSWORD).contains(&text.encode_utf16().count()) {
        return Err(format!(
            "the password in {name} has to have 1 to {} characters",
            office_lock::MAX_PASSWORD
        ));
    }
    Ok(text.to_owned())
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
                    // The sound of a transition or an effect: a name, or
                    // an object with "src".
                    v if key == "sound" => {
                        let src = v.as_str().or_else(|| v.get("src")?.as_str());
                        if let Some(s) = src.filter(|s| !s.starts_with("data:")) {
                            out.push(s.to_owned());
                            clips.push(s.to_owned());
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
///
/// A template that is encrypted is opened with the password; what went wrong
/// there is left in `failed`.
fn load_assets(
    value: &serde_json::Value,
    dir: &Path,
    limits: &Limits,
    password: Option<&str>,
    failed: &RefCell<Option<String>>,
    used: &RefCell<Vec<PathBuf>>,
) -> Assets {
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
        used.borrow_mut().push(full);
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
        let data = match password {
            Some(p) if is_template && office_lock::is_locked(&data) => {
                match office_lock::unlock(&data, p) {
                    Ok(open) => open,
                    Err(e) => {
                        failed.replace(Some(format!("{name}: {e}")));
                        return assets;
                    }
                }
            }
            _ => data,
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
        .map(|c| if kheru::steers(c) { ' ' } else { c })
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

/// JSON that holds no signs that steer a terminal: they are written as
/// numbers, which means the same.
fn harmless(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c != '\n' && kheru::steers(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads a presentation, and opens it with its password.
fn read_presentation(
    input: &str,
    password: Option<&Path>,
    limits: &Limits,
) -> Result<Vec<u8>, String> {
    let file = fs::File::open(input).map_err(|e| format!("{input}: {e}"))?;
    let data = read_bounded(file, limits.package.max_archive_bytes, input)?;
    let password = password.map(read_password).transpose()?;
    match &password {
        Some(p) if office_lock::is_locked(&data) => {
            office_lock::unlock(&data, p).map_err(|e| format!("{input}: {e}"))
        }
        None if office_lock::is_locked(&data) => Err(format!(
            "{input} is encrypted; name a file with its password with --password-file"
        )),
        _ => Ok(data),
    }
}

fn run() -> Result<bool, String> {
    let args = args()?;
    let limits = Limits::default();
    let pictures = Pictures {
        slides: args.slides.clone(),
        width: args.width,
        sheet: args.sheet,
        fonts: args.fonts.clone().unwrap_or_default(),
    };
    let draws = args.output.as_deref().is_some_and(is_picture);
    if !draws && (!args.slides.is_empty() || args.width.is_some() || args.sheet.is_some()) {
        return Err(
            "--slides, --width, --sheet and --fonts are for pictures: name an output that ends in .png"
                .into(),
        );
    }
    // An option that would do nothing is most often a slip.
    let given = [
        ("-o", args.output.is_some()),
        ("--assets", args.assets.is_some()),
        ("--data", args.data.is_some()),
        ("--password-file", args.password.is_some()),
        ("--strict", args.strict),
    ];
    let taken: &[&str] = match args.command.as_str() {
        "view" => &["-o", "--password-file"],
        "inspect" | "diagrams" => &["--password-file"],
        "check" => &["--assets", "--data", "--password-file", "--strict"],
        "expand" => &["--data"],
        "schema" | "example" => &[],
        _ => &["-o", "--assets", "--data", "--password-file", "--strict"],
    };
    if let Some((name, _)) = given.iter().find(|(n, on)| *on && !taken.contains(n)) {
        return Err(format!("{} takes no {name}", args.command));
    }
    match args.command.as_str() {
        "schema" | "example" => {
            let text = match args.input.as_deref() {
                // For programs, which do not mind the length.
                None if args.command == "schema" => {
                    eprintln!(
                        "note: this is all of it; \"kheru schema slide\" and the like print one part"
                    );
                    kheru::schema().to_string()
                }
                None => kheru::guide::NAMES.join("\n"),
                Some(name) => {
                    let found = if args.command == "schema" {
                        kheru::guide::schema_of(name).map(|s| s.to_string())
                    } else {
                        kheru::guide::example(name).map(|e| e.trim_end().to_owned())
                    };
                    found.ok_or_else(|| one_line(&kheru::guide::unknown(name)))?
                }
            };
            // A closed pipe, as in "kheru schema | head", is not a failure.
            let _ = writeln!(std::io::stdout().lock(), "{text}");
            Ok(true)
        }
        "inspect" => {
            let input = args.input.ok_or("no presentation given")?;
            let data = read_presentation(&input, args.password.as_deref(), &limits)?;
            match kheru::inspect(&data, &limits) {
                Ok(found) => {
                    let text = serde_json::to_string_pretty(&found).map_err(|e| e.to_string())?;
                    let _ = writeln!(std::io::stdout().lock(), "{}", harmless(&text));
                    Ok(true)
                }
                Err(f) => {
                    print("error", &f.problems);
                    Ok(false)
                }
            }
        }
        "diagrams" => {
            let input = args.input.ok_or("no presentation given")?;
            let data = read_presentation(&input, args.password.as_deref(), &limits)?;
            match kheru::diagrams(&data, &limits) {
                Ok(found) => {
                    let list: Vec<serde_json::Value> = found
                        .into_iter()
                        .map(|d| match d.tree {
                            Some(t) => serde_json::json!({"slide": d.slide, "name": d.name, "tree": boxes(&t)}),
                            None => serde_json::json!({"slide": d.slide, "name": d.name, "source": d.source}),
                        })
                        .collect();
                    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
                    let text = harmless(&text);
                    let _ = writeln!(std::io::stdout().lock(), "{text}");
                    Ok(true)
                }
                Err(f) => {
                    print("error", &f.problems);
                    Ok(false)
                }
            }
        }
        "view" => {
            let input = args.input.ok_or("no presentation given")?;
            let output = args
                .output
                .filter(|o| is_picture(o))
                .ok_or("view needs -o <out.png>")?;
            let data = read_presentation(&input, args.password.as_deref(), &limits)?;
            let used: Vec<PathBuf> = [Some(input.into()), args.password]
                .into_iter()
                .flatten()
                .collect();
            draw(&data, &output, &pictures, &used)?;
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
            let password = args.password.as_deref().map(read_password).transpose()?;
            let failed = RefCell::new(None);
            let used: Vec<PathBuf> = [
                Some(&input).filter(|i| *i != "-").map(PathBuf::from),
                args.data.clone(),
                args.password.clone(),
            ]
            .into_iter()
            .flatten()
            .collect();
            let used = RefCell::new(used);
            let files = |filled: &serde_json::Value| match &dir {
                Some(dir) => load_assets(filled, dir, &limits, password.as_deref(), &failed, &used),
                None => Assets::new(),
            };
            if args.command == "check" {
                let checked = kheru::review_looking_up(&json, data, &files, &limits);
                if let Some(problem) = failed.take() {
                    return Err(problem);
                }
                return match checked {
                    Ok(found) => {
                        print("warning", &found.warnings);
                        print("advice", &found.advice);
                        Ok(found.warnings.is_empty() || !args.strict)
                    }
                    Err(f) => {
                        print("error", &f.problems);
                        Ok(false)
                    }
                };
            }
            let output = args
                .output
                .ok_or("render needs -o <out.pptx> or <out.png>")?;
            let rendered = kheru::render_looking_up(&json, data, &files, &limits);
            if let Some(problem) = failed.take() {
                return Err(problem);
            }
            match rendered {
                Ok(out) => {
                    print("warning", &out.warnings);
                    print("advice", &out.advice);
                    if args.strict && !out.warnings.is_empty() {
                        return Ok(false);
                    }
                    let used = used.take();
                    if draws {
                        if password.is_some() {
                            eprintln!(
                                "note: pictures are not encrypted; everyone can look at them"
                            );
                        }
                        draw(&out.pptx, &output, &pictures, &used)?;
                        return Ok(true);
                    }
                    keep(&output, &used)?;
                    let file = match &password {
                        Some(p) => office_lock::lock(&out.pptx, p).map_err(|e| e.to_string())?,
                        None => out.pptx,
                    };
                    fs::write(&output, &file).map_err(|e| format!("{}: {e}", output.display()))?;
                    eprintln!(
                        "{}: {} slides, {} bytes",
                        output.display(),
                        out.slides,
                        file.len()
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
                "kheru: {} (\"kheru help\" tells how it is used)",
                one_line(&message)
            );
            ExitCode::from(2)
        }
    }
}
