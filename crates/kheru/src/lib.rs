//! Kheru turns a description in JSON into a PowerPoint presentation.
//!
//! ```
//! let json = r#"{"kheru": 1, "slides": [{"title": "Hello", "bullets": ["One", "Two"]}]}"#;
//! let out = kheru::render(json.as_bytes(), &kheru::Assets::new(), &kheru::Limits::default()).unwrap();
//! assert!(out.pptx.starts_with(b"PK"));
//! ```
//!
//! The way from JSON to a file has four steps, one module each: [`model`]
//! reads the JSON, [`design`] holds the theme and its layouts, [`layout`]
//! places everything on slides as a [`scene`], and [`pptx`] writes the file.
//! [`check`] looks at the scene for things a reader would stumble over.
//! [`template`] reads the design of a PPTX or POTX that is handed over, and
//! [`edit`] changes a presentation that exists.

mod advice;
mod bridge;
pub mod check;
mod code;
mod curve;
pub mod decode;
pub mod depth;
pub mod design;
mod diagram;
mod draw;
pub mod edit;
mod enliven;
mod equation;
pub mod fill;
pub mod guide;
mod highlight;
mod icons;
mod inline;
mod inspect;
pub mod layout;
mod markdown;
mod math;
pub mod media;
mod metrics;
pub mod model;
pub mod motion;
mod parts;
pub mod pptx;
mod proof;
mod rare;
mod redraw;
mod refs;
mod retree;
mod rework;
mod riders;
mod scale;
pub mod scene;
mod sites;
mod smart;
mod spread;
pub mod template;
pub mod text;
mod timeline;
mod tree;
pub mod values;
mod wind;

use std::collections::BTreeMap;
use std::fmt;

pub use decode::Problem;
use decode::{Cx, Decode};
use design::Design;
pub use inspect::inspect;
use model::Document;
/// Encrypting a finished file with a password, and opening one: the crate
/// `office-lock` of Heseb, so that a program using Kheru needs no other copy.
/// Only with the feature `password`, which is on by default.
#[cfg(feature = "password")]
pub use office_lock;
pub use redraw::{KeptDiagram, diagrams};
use scene::{Media, SceneSlide};

/// The version of the JSON format this library reads.
pub const FORMAT_VERSION: u32 = 1;

/// The files a presentation may refer to by name: pictures and templates.
pub type Assets = BTreeMap<String, Vec<u8>>;

/// How much a presentation may ask for. Input is not trusted: every limit
/// holds whatever the JSON says.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The largest JSON text in bytes.
    pub max_input_bytes: usize,
    /// How deep elements may be nested.
    pub max_depth: usize,
    /// The most slides.
    pub max_slides: usize,
    /// The most values (numbers, texts, lists, objects) in the JSON.
    pub max_values: usize,
    /// The most elements in the whole presentation.
    pub max_elements: usize,
    /// The most shapes on one slide.
    pub max_shapes_per_slide: usize,
    /// The longest single line of text in bytes.
    pub max_text_bytes: usize,
    /// The most paragraphs in the whole presentation.
    pub max_paragraphs: usize,
    /// The most pieces of differently formatted text in the whole presentation.
    pub max_runs: usize,
    /// The most pictures, sounds and films, counting each file once.
    pub max_pictures: usize,
    /// The largest single picture in bytes.
    pub max_picture_bytes: u64,
    /// The largest single sound or video file in bytes.
    pub max_clip_bytes: u64,
    /// The most bytes of all pictures, sounds and films together.
    pub max_media_bytes: u64,
    /// The longest side of a picture in pixels.
    pub max_picture_side: u32,
    /// The most columns of a table.
    pub max_table_columns: usize,
    /// The most rows of a table.
    pub max_table_rows: usize,
    /// The most data points of a chart, over all series.
    pub max_chart_points: usize,
    /// The most data points of all charts together.
    pub max_total_chart_points: usize,
    /// The longest name of a category or a series in characters.
    pub max_chart_label_chars: usize,
    /// How long the work may take; `None` for no limit. The time is looked
    /// at between steps, so a little more can pass.
    pub max_time: Option<std::time::Duration>,
    /// The most series of a chart.
    pub max_chart_series: usize,
    /// The most effects one slide plays, counting every paragraph that
    /// comes by itself; a long path counts as several.
    pub max_effects_per_slide: usize,
    /// The most effects of the whole presentation.
    pub max_effects: usize,
    /// The most pieces of all outlines (curves and polygons) together.
    pub max_outline_pieces: usize,
    /// The most comments and answers of a presentation.
    pub max_comments: usize,
    /// The limits of the file that is written or read.
    pub package: kheru_ooxml::Limits,
    /// What filling in data may cost.
    pub data: fill::FillLimits,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 16 << 20,
            max_depth: 32,
            max_slides: 500,
            max_values: 500_000,
            max_elements: 20_000,
            max_shapes_per_slide: 2_000,
            max_text_bytes: 20_000,
            max_paragraphs: 100_000,
            max_runs: 300_000,
            max_pictures: 2_000,
            max_picture_bytes: 32 << 20,
            max_clip_bytes: 200 << 20,
            max_media_bytes: 240 << 20,
            max_picture_side: 16_384,
            max_table_columns: 40,
            max_table_rows: 200,
            max_chart_points: 4000,
            max_total_chart_points: 200_000,
            max_chart_label_chars: 255,
            max_time: Some(std::time::Duration::from_secs(60)),
            max_chart_series: 60,
            max_effects_per_slide: 1000,
            max_effects: 20_000,
            max_outline_pieces: 200_000,
            max_comments: 2000,
            package: kheru_ooxml::Limits::default(),
            data: fill::FillLimits {
                max_nodes: 500_000,
                max_bytes: 16 * 1024 * 1024,
                max_work: 50_000_000,
                ..fill::FillLimits::default()
            },
        }
    }
}

/// Why no presentation was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// What is wrong, each with the place in the JSON.
    pub problems: Vec<Problem>,
}

impl Failure {
    fn one(message: impl Into<String>) -> Self {
        Self {
            problems: vec![Problem::new("", message)],
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, p) in self.problems.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{p}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

/// A finished presentation.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// The file.
    pub pptx: Vec<u8>,
    /// Things worth a look, such as text that does not fit.
    pub warnings: Vec<Problem>,
    /// What would make the presentation better, though nothing is wrong.
    pub advice: Vec<Problem>,
    /// The number of slides.
    pub slides: usize,
}

/// A presentation that is read and laid out, ready to be written or drawn.
pub struct Laid {
    /// The presentation as read.
    pub document: Document,
    /// The design.
    pub design: Design,
    /// The slides.
    pub slides: Vec<SceneSlide>,
    /// The pictures.
    pub media: Vec<Media>,
    /// The sounds and films.
    pub clips: Vec<media::Clip>,
    /// Things worth a look.
    pub warnings: Vec<Problem>,
    /// What would make the presentation better, though nothing is wrong.
    pub advice: Vec<Problem>,
    /// Whether comments are written in the form PowerPoint writes since 2021.
    pub newer_comments: bool,
    /// The template the design was read from, or the file that is changed.
    pub template: Option<template::Template>,
    /// With a file that is changed: what is left to do when it is written.
    pub plan: Option<pptx::Plan>,
}

/// Reads the JSON into a presentation, or says everything that is wrong with it.
pub fn parse(json: &[u8], limits: &Limits) -> Result<Document, Failure> {
    read(json, None, limits).map(|r| r.document)
}

/// A document that was read.
struct Read {
    document: Document,
    /// The JSON it was read from, with the data filled in.
    value: serde_json::Value,
    /// The values that were filled in, if the document asked for data.
    values: Option<medu_template::Filler>,
    /// What was read although it is spelled in another way.
    notes: Vec<Problem>,
    /// Properties under another name, see [`Cx::renamed`].
    renamed: Vec<(String, String, &'static str)>,
}

/// The JSON with every property under the name it is known by, for those who
/// look in it for the names of files.
fn with_known_names(
    value: &serde_json::Value,
    renamed: &[(String, String, &'static str)],
) -> serde_json::Value {
    let mut out = value.clone();
    // What lies deeper comes first: its place holds the names as given.
    let mut renamed: Vec<_> = renamed.iter().collect();
    renamed.sort_by_key(|(at, ..)| std::cmp::Reverse(at.matches('/').count()));
    for (at, given, name) in renamed {
        if let Some(serde_json::Value::Object(map)) = out.pointer_mut(at)
            && let Some(v) = map.remove(given)
            && map.get(*name).is_none_or(serde_json::Value::is_null)
        {
            map.insert((*name).to_owned(), v);
        }
    }
    out
}

/// The JSON of a document with its data filled in: repetitions, conditions
/// and components are resolved, and placeholders stand as their values.
/// A problem found after the filling names its place in this; one found
/// while filling names its place in the document as written.
pub fn expand(
    json: &[u8],
    data: Option<&serde_json::Value>,
    limits: &Limits,
) -> Result<serde_json::Value, Failure> {
    read(json, data, limits)
        .map(|r| r.value)
        .map_err(|f| Failure {
            problems: tidy_all(f.problems),
        })
}

fn read(json: &[u8], data: Option<&serde_json::Value>, limits: &Limits) -> Result<Read, Failure> {
    if json.len() > limits.max_input_bytes {
        return Err(Failure::one(format!(
            "the input has {} bytes; {} is the most",
            json.len(),
            limits.max_input_bytes
        )));
    }
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json);
    // Every value costs far more memory once it is read than its text takes
    // up, so they are counted first. Two values are parted by a comma.
    let (mut values, mut in_text, mut skip) = (1usize, false, false);
    for &b in json {
        if skip {
            skip = false;
        } else if in_text {
            match b {
                b'\\' => skip = true,
                b'"' => in_text = false,
                _ => {}
            }
        } else if b == b'"' {
            in_text = true;
        } else if b == b',' {
            values += 1;
        }
    }
    if values > limits.max_values {
        return Err(Failure::one(format!(
            "the input has more than {} values",
            limits.max_values
        )));
    }
    // serde_json refuses nesting beyond 128 levels by itself.
    let value: serde_json::Value = serde_json::from_slice(json)
        .map_err(|e| Failure::one(format!("the input is not JSON: {e}")))?;
    let serde_json::Value::Object(map) = &value else {
        return Err(Failure::one(
            "the input must be a JSON object with \"kheru\" and \"slides\"",
        ));
    };
    match map.get("kheru").and_then(serde_json::Value::as_u64) {
        Some(v) if v == u64::from(FORMAT_VERSION) => {}
        Some(v) => {
            return Err(Failure {
                problems: vec![
                    Problem::new("/kheru", format!("this is format version {v}; this program reads version {FORMAT_VERSION}"))
                        .hint("use a newer version of Kheru, or write \"kheru\": 1"),
                ],
            });
        }
        None => {
            return Err(Failure {
                problems: vec![
                    Problem::new("/kheru", "the version of the format is missing")
                        .hint("add \"kheru\": 1"),
                ],
            });
        }
    }
    // Data is filled in before anything is checked: what is checked is
    // the document that results.
    let mut values = None;
    let mut value = if fill::is_template(&value) || data.is_some() {
        let mut bounds = limits.data.clone();
        let until = limits.max_time.map(|t| std::time::Instant::now() + t);
        bounds.deadline = bounds.deadline.or(until);
        let (filled, used) =
            fill::expand(&value, data, &bounds).map_err(|problems| Failure { problems })?;
        values = Some(used);
        filled
    } else {
        value
    };
    let serde_json::Value::Object(map) = &value else {
        return Err(Failure::one("the input could not be read"));
    };
    if let Some(serde_json::Value::Array(slides)) = map.get("slides")
        && slides.len() > limits.max_slides
    {
        return Err(Failure {
            problems: vec![Problem::new(
                "/slides",
                format!("{} slides; {} is the most", slides.len(), limits.max_slides),
            )],
        });
    }
    let mut cx = Cx::new(limits.max_depth);
    cx.icons = model::OwnIcons::names(map);
    refs::count(&mut value, &mut cx);
    let document = Document::decode(&value, &mut cx);
    let notes = std::mem::take(&mut cx.notes);
    let renamed = std::mem::take(&mut cx.renamed);
    let problems = cx.finish();
    match document {
        Some(document) if problems.is_empty() => Ok(Read {
            document,
            value,
            values,
            notes,
            renamed,
        }),
        _ if problems.is_empty() => Err(Failure::one("the input could not be read")),
        _ => Err(Failure { problems }),
    }
}

/// Makes the path of a problem match the JSON as it was written.
///
/// The layout sees every piece of content as a list, also where the author
/// wrote a single value, and it sees shortcuts such as "bullets" as the
/// elements they stand for. Its paths can therefore name an index or an
/// "items" that the JSON does not have; those steps are dropped here.
fn settle(path: &str, root: &serde_json::Value) -> String {
    use serde_json::Value;
    let mut out = String::new();
    let mut at = Some(root);
    for step in path.split('/').skip(1) {
        let key = step.replace("~1", "/").replace("~0", "~");
        let is_index = !step.is_empty() && step.bytes().all(|b| b.is_ascii_digit());
        let next = match at {
            Some(Value::Array(items)) => match step.parse::<usize>() {
                Ok(i) if is_index => Some(items.get(i)),
                // A name where the JSON has a list: a shortcut.
                _ => None,
            },
            Some(Value::Object(map)) => match map.get(&key) {
                Some(v) => Some(Some(v)),
                // An index where the JSON has a single value.
                None if is_index => None,
                None => Some(None),
            },
            // The text of a cell that is a text alone.
            Some(Value::String(_) | Value::Number(_)) if step == "content" => None,
            Some(_) if is_index => None,
            _ => Some(None),
        };
        if let Some(next) = next {
            out.push('/');
            out.push_str(step);
            at = next;
        }
    }
    out
}

/// Whether a character has no place in a message: control characters, which
/// steer a terminal, those that end a line or turn the direction of writing
/// around, so that a line reads other than it is, and those nobody sees.
pub fn steers(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}'
            | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}'
            | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// Makes a problem safe and short enough to show: its texts quote the
/// JSON, which may hold very long names, line ends and characters that
/// steer a terminal.
fn tidy(mut p: Problem) -> Problem {
    fn clean(text: &str, most: usize) -> String {
        let mut out: String = text
            .chars()
            .take(most)
            .map(|c| if steers(c) { ' ' } else { c })
            .collect();
        if text.chars().nth(most).is_some() {
            out.push_str("...");
        }
        out
    }
    p.path = clean(&p.path, 300);
    p.message = clean(&p.message, 400);
    p.hint = p.hint.map(|h| clean(&h, 400));
    p
}

fn tidy_all(problems: Vec<Problem>) -> Vec<Problem> {
    problems.into_iter().map(tidy).collect()
}

/// Reads the JSON and places everything on slides.
pub fn lay_out(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Laid, Failure> {
    lay_out_with_data(json, None, assets, limits)
}

/// As [`lay_out`], with data that is laid over the `data` of the document.
pub fn lay_out_with_data(
    json: &[u8],
    data: Option<&serde_json::Value>,
    assets: &Assets,
    limits: &Limits,
) -> Result<Laid, Failure> {
    lay_out_from(json, data, Files::Given(assets), limits)
}

/// Where the files a presentation names come from.
#[derive(Clone, Copy)]
enum Files<'a> {
    /// They were handed over.
    Given(&'a Assets),
    /// They are looked up once the document is read and its data filled in.
    Found(&'a dyn Fn(&serde_json::Value) -> Assets),
}

fn lay_out_from(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: Files,
    limits: &Limits,
) -> Result<Laid, Failure> {
    match lay_out_raw(json, data, files, limits) {
        Ok(mut laid) => {
            laid.warnings = tidy_all(laid.warnings);
            laid.advice = tidy_all(laid.advice);
            Ok(laid)
        }
        Err(f) => Err(Failure {
            problems: tidy_all(f.problems),
        }),
    }
}

fn lay_out_raw(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: Files,
    limits: &Limits,
) -> Result<Laid, Failure> {
    let started = std::time::Instant::now();
    let late = || limits.max_time.is_some_and(|t| started.elapsed() > t);
    let too_late = || {
        Failure::one(format!(
            "the work took longer than {} seconds",
            limits.max_time.unwrap_or_default().as_secs_f64()
        ))
    };
    let Read {
        mut document,
        value,
        values,
        notes,
        renamed,
    } = read(json, data, limits)?;
    let found;
    let assets: &Assets = match files {
        Files::Given(assets) => assets,
        Files::Found(look_up) => {
            found = if renamed.is_empty() {
                look_up(&value)
            } else {
                look_up(&with_known_names(&value, &renamed))
            };
            &found
        }
    };
    let mut problems = Vec::new();
    if let Some(lang) = &document.lang
        && !kheru_ooxml::text::is_lang(lang)
    {
        let short: String = lang.chars().take(40).collect();
        problems.push(
            Problem::new("/lang", format!("\"{short}\" is not a language code"))
                .hint("use a code such as \"en-US\" or \"de\""),
        );
        document.lang = None;
    }
    let editing = document.edit.is_some();
    if editing {
        if document.template.is_some() {
            problems.push(
                Problem::new(
                    "/template",
                    "\"template\" and \"edit\" cannot be used together",
                )
                .hint("a file that is changed keeps its own design"),
            );
        }
        if !document.slides.is_empty() {
            problems.push(
                Problem::new(
                    "/slides",
                    "\"slides\" makes a new presentation; with \"edit\" a file is changed",
                )
                .hint("add slides to the file with {\"add\": {...}} in \"changes\""),
            );
        }
    } else {
        if !document.changes.is_empty() {
            problems.push(Problem::new(
                "/changes",
                "\"changes\" needs \"edit\" with the name of the file to change",
            ));
        }
        if document.slides.is_empty() {
            problems.push(Problem::new(
                "/slides",
                "a presentation needs at least one slide",
            ));
        }
    }
    let mut early = notes;
    if document.variant.is_some() && document.template.is_none() {
        early.push(
            Problem::new(
                "/variant",
                "\"variant\" is not used: there is no \"template\"",
            )
            .hint("it chooses one of the variants of a design (.thmx)"),
        );
    }
    // What the reader says about "the template" is said about "the file" when
    // it is one that is changed.
    let renamed = |mut p: Problem| {
        if editing {
            p.path = "/edit".into();
            p.message = p.message.replace("the template", "the file");
            p.hint = p.hint.map(|h| h.replace("the template", "the file"));
        }
        p
    };
    let mut template = match document.edit.as_ref().or(document.template.as_ref()) {
        Some(name) => match assets.get(name) {
            Some(bytes) => {
                let deadline = limits.max_time.map(|t| started + t);
                let wanted = if editing {
                    template::Wanted::default()
                } else {
                    template::Wanted {
                        variant: document.variant,
                        size: value.get("size").is_some().then_some(document.size),
                    }
                };
                match template::read(bytes, &limits.package, editing, wanted, deadline) {
                    Ok(mut t) => {
                        early.extend(std::mem::take(&mut t.warnings).into_iter().map(renamed));
                        Some(t)
                    }
                    Err(p) => {
                        problems.push(renamed(p));
                        None
                    }
                }
            }
            None => {
                let short: String = name.chars().take(80).collect();
                problems.push(
                    Problem::new(
                        if editing { "/edit" } else { "/template" },
                        format!("no file named \"{short}\" was handed over"),
                    )
                    .hint("pass the .pptx, .potx or .thmx file with the request"),
                );
                None
            }
        },
        None => None,
    };
    let design = match &template {
        Some(t) => {
            // Colours, fonts and the size of the slides are the template's.
            let whose = if editing { "file" } else { "template" };
            if document.theme.0 != model::ThemeParts::default() {
                early.push(Problem::new(
                    "/theme",
                    format!("\"theme\" is not used: the {whose} brings its own colours and fonts"),
                ));
            }
            let same = (t.design.size.width - document.size.width).abs() < 1.0
                && (t.design.size.height - document.size.height).abs() < 1.0;
            if value.get("size").is_some() && (editing || !same) {
                early.push(Problem::new(
                    "/size",
                    format!("\"size\" is not used: the slides have the size of the {whose}"),
                ));
            }
            // The author and the date still sign comments that name nobody.
            let mut kept = model::Info::default();
            kept.author.clone_from(&document.info.author);
            kept.date.clone_from(&document.info.date);
            let signs = document.changes.iter().any(|c| {
                !c.comments.is_empty() || c.add.as_ref().is_some_and(|s| !s.comments.is_empty())
            });
            if editing && !signs && kept != model::Info::default() {
                early.push(Problem::new(
                    "/info",
                    "the file keeps its author and its date",
                ).hint("\"title\", \"subject\" and \"keywords\" change the properties of the file; \"author\" and \"date\" only sign new comments that name nobody"));
            }
            if editing
                && document.transition.is_some()
                && !document.changes.iter().any(|c| c.add.is_some())
            {
                early.push(Problem::new(
                    "/transition",
                    "\"transition\" is not used: it holds for new slides, and none is added",
                ));
            }
            t.design.clone()
        }
        None => Design::builtin(&document.theme.0, document.size, &mut problems),
    };
    if !problems.is_empty() {
        return Err(Failure { problems });
    }
    let (mut slides, plan, media, clips, newer_comments, errors, mut warnings) = {
        let mut builder = layout::Builder::new(&design, &document, assets, limits);
        builder.deadline = limits.max_time.map(|t| started + t);
        builder.values = values;
        let mut slides: Vec<SceneSlide> = Vec::new();
        let mut plan = None;
        match template.as_mut().filter(|_| editing) {
            Some(file) => {
                let (p, s) = edit::apply(file, &document, &mut builder);
                (plan, slides) = (Some(p), s);
            }
            None => {
                for (i, s) in document.slides.iter().enumerate() {
                    if builder.spent() {
                        break;
                    }
                    slides.push(builder.slide(s, i, &document.footer));
                }
            }
        }
        builder.close();
        (
            slides,
            plan,
            builder.media,
            builder.clips,
            builder.newer_comments,
            builder.errors,
            builder.warnings,
        )
    };
    // Told only now: a slide that is taken out takes its objects along.
    if let Some(file) = &template {
        let kept = plan.as_ref().map(|p: &pptx::Plan| {
            let names = p.order.iter().filter_map(|slot| match slot {
                pptx::Slot::Kept(name) => Some(name.as_str()),
                pptx::Slot::New(_) => None,
            });
            names.collect::<std::collections::HashSet<&str>>()
        });
        early.extend(file.told_objects(kept.as_ref()).map(renamed));
    }
    early.append(&mut warnings);
    let mut warnings = early;
    if !errors.is_empty() {
        let problems = errors
            .into_iter()
            .map(|p| Problem {
                path: settle(&p.path, &value),
                ..p
            })
            .collect();
        return Err(Failure { problems });
    }
    // What a template puts behind its slides is looked at as it is drawn.
    let drawn = kheru_view::Limits {
        package: limits.package.clone(),
        max_time: limits.max_time.map_or(check::MAX_DRAWING, |t| {
            t.saturating_sub(started.elapsed()).min(check::MAX_DRAWING)
        }),
        ..kheru_view::Limits::default()
    };
    let mut photos: std::collections::HashMap<usize, check::Photo> =
        std::collections::HashMap::new();
    let mut behind = check::Backs::new(template.as_ref().map(|t| &t.package), &drawn);
    for slide in &mut slides {
        if late() {
            return Err(too_late());
        }
        let master = design.master(slide.master);
        let usual = master.of_layout(slide.layout);
        let design = master.of_slide(slide.layout, slide.turned);
        // A slide that goes without the artwork of its layout has nothing of
        // it behind it.
        let back = if slide.bare {
            None
        } else {
            behind.of(design, slide)
        };
        // Of a drawing the bitmap of it is looked at.
        let photo = slide.background_bitmap.or(slide.background_picture);
        let photo = photo.map(|i| {
            photos
                .entry(i)
                .or_insert_with(|| check::Photo::of(&media[i]))
        });
        let photo = photo.map(|p| &*p);
        let back = back.as_ref();
        check::lift(design, slide, (back, photo));
        check::settle(design, usual, slide, (back, photo));
        check::slide(design, slide, (back, photo), &mut warnings);
    }
    if behind.late {
        warnings.push(Problem::new(
            "/template",
            "drawing the layouts of the template took too long; behind some slides only the colour of the background was looked at",
        ));
    }
    check::close(&mut warnings);
    let mut advice = advice::of(&document, &slides);
    for w in warnings.iter_mut().chain(&mut advice) {
        w.path = settle(&w.path, &value);
    }
    Ok(Laid {
        document,
        design,
        slides,
        media,
        clips,
        warnings,
        advice,
        newer_comments,
        template,
        plan,
    })
}

/// Makes a presentation from JSON.
///
/// `assets` holds the files the JSON refers to by name. Nothing is read from
/// disk or from the network.
pub fn render(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Output, Failure> {
    render_with_data(json, None, assets, limits)
}

/// As [`render`], with data that is laid over the `data` of the document:
/// the same description gives another presentation for other data.
pub fn render_with_data(
    json: &[u8],
    data: Option<&serde_json::Value>,
    assets: &Assets,
    limits: &Limits,
) -> Result<Output, Failure> {
    render_from(json, data, Files::Given(assets), limits)
}

/// As [`render_with_data`], for a caller that does not know which files a
/// document names before its data is filled in: `files` is given the
/// filled document and hands over the files it names. The data is filled
/// in once.
pub fn render_looking_up(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: &dyn Fn(&serde_json::Value) -> Assets,
    limits: &Limits,
) -> Result<Output, Failure> {
    render_from(json, data, Files::Found(files), limits)
}

fn render_from(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: Files,
    limits: &Limits,
) -> Result<Output, Failure> {
    let started = std::time::Instant::now();
    let mut laid = lay_out_from(json, data, files, limits)?;
    // The file of a template is written into, not copied.
    let package = laid
        .template
        .as_mut()
        .map(|t| std::mem::take(&mut t.package));
    let scene = pptx::Scene {
        newer_comments: laid.newer_comments,
        design: &laid.design,
        slides: &laid.slides,
        media: &laid.media,
        clips: &laid.clips,
        info: &laid.document.info,
        lang: laid.document.lang.as_deref(),
        template: laid.template.as_ref(),
        plan: laid.plan.as_ref(),
        limits: &limits.package,
        deadline: limits.max_time.map(|t| started + t),
    };
    let pptx = pptx::write(&scene, package)
        .map_err(|e| Failure::one(format!("the file could not be written: {e}")))?;
    Ok(Output {
        pptx,
        slides: laid
            .plan
            .as_ref()
            .map_or(laid.slides.len(), |p| p.order.len()),
        warnings: laid.warnings,
        advice: laid.advice,
    })
}

/// Says what is wrong with a presentation, and what is worth a look, without
/// writing a file.
pub fn check(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Vec<Problem>, Failure> {
    lay_out(json, assets, limits).map(|l| l.warnings)
}

/// As [`check`], with data that is laid over the `data` of the document.
pub fn check_with_data(
    json: &[u8],
    data: Option<&serde_json::Value>,
    assets: &Assets,
    limits: &Limits,
) -> Result<Vec<Problem>, Failure> {
    lay_out_with_data(json, data, assets, limits).map(|l| l.warnings)
}

/// As [`check_with_data`], with the files looked up as in
/// [`render_looking_up`].
pub fn check_looking_up(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: &dyn Fn(&serde_json::Value) -> Assets,
    limits: &Limits,
) -> Result<Vec<Problem>, Failure> {
    lay_out_from(json, data, Files::Found(files), limits).map(|l| l.warnings)
}

/// What [`review_looking_up`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Review {
    /// Things worth a look, such as text that does not fit.
    pub warnings: Vec<Problem>,
    /// What would make the presentation better, though nothing is wrong.
    pub advice: Vec<Problem>,
}

/// As [`check_looking_up`], with the advice as well.
pub fn review_looking_up(
    json: &[u8],
    data: Option<&serde_json::Value>,
    files: &dyn Fn(&serde_json::Value) -> Assets,
    limits: &Limits,
) -> Result<Review, Failure> {
    lay_out_from(json, data, Files::Found(files), limits).map(|l| Review {
        warnings: l.warnings,
        advice: l.advice,
    })
}

/// The JSON Schema of a presentation.
pub fn schema() -> serde_json::Value {
    model::schema()
}

#[cfg(test)]
mod tests {
    use super::settle;

    #[test]
    fn paths_follow_the_json_as_written() {
        let v = serde_json::json!({"slides": [{
            "content": {"type": "picture", "src": "x"},
            "bullets": ["a", "b"],
            "left": [{"type": "numbers", "items": [{"value": "1"}]}],
            "a/b": {"c~d": 1}
        }]});
        // A single value where a list may stand has no index.
        assert_eq!(
            settle("/slides/0/content/0/src", &v),
            "/slides/0/content/src"
        );
        // A shortcut is a plain list: it has no "items".
        assert_eq!(
            settle("/slides/0/bullets/items/1/0", &v),
            "/slides/0/bullets/1"
        );
        // What is written out stays as it is.
        assert_eq!(
            settle("/slides/0/left/0/items/0/value", &v),
            "/slides/0/left/0/items/0/value"
        );
        assert_eq!(settle("/slides/0/a~1b/c~0d", &v), "/slides/0/a~1b/c~0d");
        // Names the JSON does not have are kept: they may be what is missing.
        assert_eq!(settle("/slides/0/title", &v), "/slides/0/title");
        assert_eq!(settle("/slides/7/title", &v), "/slides/7/title");
        assert_eq!(settle("", &v), "");
    }
}
