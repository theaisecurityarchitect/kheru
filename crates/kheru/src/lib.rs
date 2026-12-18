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

pub mod check;
pub mod decode;
pub mod design;
pub mod layout;
mod metrics;
pub mod model;
mod parts;
pub mod pptx;
pub mod scene;
pub mod text;
pub mod values;

use std::collections::BTreeMap;
use std::fmt;

pub use decode::Problem;
use decode::{Cx, Decode};
use design::Design;
use model::Document;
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
    /// The most elements in the whole presentation.
    pub max_elements: usize,
    /// The longest single run of text in bytes.
    pub max_text_bytes: usize,
    /// The largest single picture in bytes.
    pub max_picture_bytes: u64,
    /// The most bytes of all pictures together.
    pub max_media_bytes: u64,
    /// The longest side of a picture in pixels.
    pub max_picture_side: u32,
    /// The most columns of a table.
    pub max_table_columns: usize,
    /// The most rows of a table.
    pub max_table_rows: usize,
    /// The most data points of a chart, over all series.
    pub max_chart_points: usize,
    /// The most series of a chart.
    pub max_chart_series: usize,
    /// The limits of the file that is written or read.
    pub package: kheru_ooxml::Limits,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 16 << 20,
            max_depth: 32,
            max_slides: 500,
            max_elements: 20_000,
            max_text_bytes: 20_000,
            max_picture_bytes: 32 << 20,
            max_media_bytes: 256 << 20,
            max_picture_side: 16_384,
            max_table_columns: 40,
            max_table_rows: 200,
            max_chart_points: 4000,
            max_chart_series: 60,
            package: kheru_ooxml::Limits::default(),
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
    /// Things worth a look.
    pub warnings: Vec<Problem>,
}

/// Reads the JSON into a presentation, or says everything that is wrong with it.
pub fn parse(json: &[u8], limits: &Limits) -> Result<Document, Failure> {
    read(json, limits).map(|(document, _)| document)
}

fn read(json: &[u8], limits: &Limits) -> Result<(Document, serde_json::Value), Failure> {
    if json.len() > limits.max_input_bytes {
        return Err(Failure::one(format!(
            "the input has {} bytes; {} is the most",
            json.len(),
            limits.max_input_bytes
        )));
    }
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json);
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
    let document = Document::decode(&value, &mut cx);
    let problems = cx.finish();
    match document {
        Some(d) if problems.is_empty() => Ok((d, value)),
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

/// Reads the JSON and places everything on slides.
pub fn lay_out(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Laid, Failure> {
    let (document, value) = read(json, limits)?;
    let mut problems = Vec::new();
    if document.slides.is_empty() {
        problems.push(Problem::new(
            "/slides",
            "a presentation needs at least one slide",
        ));
    }
    if document.template.is_some() {
        problems.push(
            Problem::new("/template", "templates are not supported yet")
                .hint("leave it out and choose a \"theme\""),
        );
    }
    let design = Design::builtin(&document.theme.0, document.size, &mut problems);
    if !problems.is_empty() {
        return Err(Failure { problems });
    }
    let (slides, media, errors, mut warnings) = {
        let mut builder = layout::Builder::new(&design, &document, assets, limits);
        let slides: Vec<SceneSlide> = document
            .slides
            .iter()
            .enumerate()
            .map(|(i, s)| builder.slide(s, i, &document.footer))
            .collect();
        (slides, builder.media, builder.errors, builder.warnings)
    };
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
    for slide in &slides {
        check::slide(&design, slide, &mut warnings);
    }
    for w in &mut warnings {
        w.path = settle(&w.path, &value);
    }
    Ok(Laid {
        document,
        design,
        slides,
        media,
        warnings,
    })
}

/// Makes a presentation from JSON.
///
/// `assets` holds the files the JSON refers to by name. Nothing is read from
/// disk or from the network.
pub fn render(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Output, Failure> {
    let laid = lay_out(json, assets, limits)?;
    let scene = pptx::Scene {
        design: &laid.design,
        slides: &laid.slides,
        media: &laid.media,
        info: &laid.document.info,
        lang: laid.document.lang.as_deref(),
    };
    let pptx = pptx::write(&scene)
        .map_err(|e| Failure::one(format!("the file could not be written: {e}")))?;
    Ok(Output {
        pptx,
        slides: laid.slides.len(),
        warnings: laid.warnings,
    })
}

/// Says what is wrong with a presentation, and what is worth a look, without
/// writing a file.
pub fn check(json: &[u8], assets: &Assets, limits: &Limits) -> Result<Vec<Problem>, Failure> {
    lay_out(json, assets, limits).map(|l| l.warnings)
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
