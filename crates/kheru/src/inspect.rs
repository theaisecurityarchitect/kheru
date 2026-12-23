//! What a presentation holds that changes can name, as JSON: its slides by
//! number, and their shapes by name. A program reads this before it writes
//! `changes`.
//!
//! The file is not trusted, and neither is what it says: texts are cut
//! short, and how much is listed is limited.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use kheru_ooxml::xml::Element;
use kheru_ooxml::{chartex, ns};
use serde_json::{Map, Value, json};

use crate::edit::{is_shape, paragraphs, placeholder, shape_name};
use crate::redraw::{Origin, failed, props, tags_of};
use crate::template::Template;
use crate::{Failure, Limits, Problem};

/// The most characters of a text that are shown.
pub const MAX_TEXT: usize = 120;
/// The longest name in characters. A longer one is cut, and the shape is
/// listed without the word that would change it.
pub const MAX_NAME: usize = 255;
/// The most shapes of one slide that are listed.
pub const MAX_SHAPES: usize = 300;
/// About how many bytes the shapes of all slides may take, and what is said
/// of the slides themselves as well.
pub const MAX_BYTES: usize = 1 << 20;
/// How deep groups are followed.
const DEPTH: usize = 300;

/// The beginning of a text on one line, without signs that steer or hide.
fn start(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() || crate::steers(c) {
            gap = count > 0;
            continue;
        }
        if count + usize::from(gap) >= MAX_TEXT {
            out.push_str("...");
            break;
        }
        if std::mem::take(&mut gap) {
            out.push(' ');
            count += 1;
        }
        out.push(c);
        count += 1;
    }
    out
}

/// The beginning of the text below an element, paragraph by paragraph.
fn text_in(e: &Element) -> String {
    let mut lines = Vec::new();
    paragraphs(e, &mut lines, 0);
    start(&lines.join(" "))
}

fn put(map: &mut Map<String, Value>, key: &str, text: String) {
    if !text.is_empty() {
        map.insert(key.into(), text.into());
    }
}

/// About how many bytes a value takes when it is printed, with signs that
/// steer written as numbers.
fn weight(v: &Value) -> usize {
    let one = |c: char| match c {
        '"' | '\\' => 2,
        c if crate::steers(c) => 6 * c.len_utf16(),
        c => c.len_utf8(),
    };
    match v {
        Value::String(s) => s.chars().map(one).sum::<usize>() + 4,
        Value::Array(list) => list.iter().map(weight).sum::<usize>() + 4,
        Value::Object(map) => map.iter().map(|(k, v)| k.len() + 6 + weight(v)).sum(),
        _ => 8,
    }
}

/// What a part of the file says about a chart, a SmartArt graphic or a
/// diagram, and whether a change can do something with it.
type Told = (Map<String, Value>, bool);

struct Look<'a> {
    file: &'a Template,
    /// The limits, with the time at which reading has to be over.
    limits: Limits,
    /// The parts that were read. Many shapes may show the same one.
    known: BTreeMap<String, Told>,
    /// Bytes the shapes may still take.
    room: usize,
}

impl Look<'_> {
    fn late(&self) -> bool {
        let end = self.limits.package.deadline;
        end.is_some_and(|d| Instant::now() >= d)
    }

    /// What a part says, read once however often it is shown.
    fn part(&mut self, name: String, read: fn(&Self, &str) -> Option<Told>) -> Told {
        if let Some(told) = self.known.get(&name) {
            return told.clone();
        }
        let told = read(self, &name).unwrap_or_default();
        self.known.insert(name, told.clone());
        told
    }

    fn source_of(&self, tags: &str) -> Option<Told> {
        let origin = Origin::read(&self.file.package, tags, &self.limits)?;
        let mut out = Map::new();
        put(&mut out, "source", start(&origin.source));
        Some((out, true))
    }

    fn boxes_of(&self, data: &str) -> Option<Told> {
        fn names<'a>(boxes: &'a [crate::model::BoxNode], out: &mut Vec<&'a str>) {
            for b in boxes {
                if out.len() >= MAX_TEXT {
                    return;
                }
                out.push(&b.name);
                names(&b.children, out);
            }
        }
        let root = self.file.package.xml(data, &self.limits.package).ok()?;
        let boxes = crate::smart::boxes(&root)?;
        let mut all = Vec::new();
        names(&boxes, &mut all);
        let mut out = Map::new();
        put(&mut out, "text", start(&all.join(" ")));
        Some((out, true))
    }

    /// The title of a chart, and what a change needs to know of its data.
    fn chart_of(&self, part: &str) -> Option<Told> {
        let package = &self.file.package;
        let root = package.xml(part, &self.limits.package).ok()?;
        let mut out = Map::new();
        let most = self.limits.max_chart_points;
        let (series, categories) = if root.is(chartex::NS_CX, "chartSpace") {
            let title = crate::retree::title(&root).unwrap_or_default();
            put(&mut out, "text", start(&title));
            if crate::retree::read(&root, most).is_some() {
                out.insert("tree".into(), true.into());
                return Some((out, true));
            }
            match crate::retree::rows(&root, most) {
                Ok(rows) => rows.legend(),
                Err(_) => return Some((out, false)),
            }
        } else if root.is(ns::C, "chartSpace") {
            let title = root.path(ns::C, &["chart", "title"]);
            put(&mut out, "text", title.map(text_in).unwrap_or_default());
            if crate::rework::is_fixed(&root) || self.is_counted(part, &root) {
                out.insert("fixed".into(), true.into());
            }
            crate::rework::legend(&root)
        } else {
            return None;
        };
        // One with more series than are allowed cannot be changed, so the
        // list is never cut without a word.
        let more = series.len().saturating_sub(self.limits.max_chart_series);
        let names = series.iter().take(self.limits.max_chart_series);
        out.insert("series".into(), names.map(|n| start(n)).collect());
        if more > 0 {
            out.insert("more_series".into(), more.into());
            out.insert("fixed".into(), true.into());
        }
        if let Some(n) = categories.filter(|n| *n > 0) {
            out.insert("categories".into(), n.into());
        }
        Some((out, true))
    }

    /// Whether the workbook of a chart counts its values, as that of a
    /// histogram.
    fn is_counted(&self, part: &str, root: &Element) -> bool {
        let Some(cell) = crate::rework::may_be_counted(root) else {
            return false;
        };
        let package = &self.file.package;
        let rels = package.rels(part).into_iter().flat_map(|r| r.iter());
        rels.filter(|r| r.rel_type == ns::rel::PACKAGE && !r.external)
            .filter_map(|r| package.get(&package.target(part, &r.id)?))
            .any(|p| crate::rework::counts(&p.data, &cell, &self.limits.package))
    }

    /// What a shape is, which word of a change names it, and more about it.
    fn kind(
        &mut self,
        slide: &str,
        shape: &Element,
    ) -> (&'static str, Option<&'static str>, Map<String, Value>) {
        let mut more = Map::new();
        match shape.local() {
            "sp" => {
                let words = shape.elements().find(|e| e.local() == "txBody");
                put(&mut more, "text", words.map(text_in).unwrap_or_default());
                let is_box = placeholder(shape).is_some()
                    || shape
                        .path(ns::P, &["nvSpPr", "cNvSpPr"])
                        .is_some_and(|p| matches!(p.attr("txBox"), Some("1" | "true")));
                let kind = if is_box { "text" } else { "shape" };
                (kind, words.map(|_| "texts"), more)
            }
            "pic" => {
                let of = shape.path(ns::P, &["nvPicPr", "nvPr"]);
                let has = |names: &[&str]| {
                    of.is_some_and(|p| p.elements().any(|e| names.contains(&e.local())))
                };
                if has(&["videoFile", "quickTimeFile"]) {
                    ("video", None, more)
                } else if has(&["audioFile", "wavAudioFile", "audioCd"]) {
                    ("audio", None, more)
                } else {
                    ("picture", Some("pictures"), more)
                }
            }
            "cxnSp" => ("line", None, more),
            "grpSp" => {
                let tags = tags_of(shape).and_then(|id| self.file.package.target(slide, id));
                match tags.map(|t| self.part(t, Self::source_of)) {
                    Some((more, true)) => ("diagram", Some("diagrams"), more),
                    _ => ("group", None, more),
                }
            }
            "graphicFrame" => {
                let package = &self.file.package;
                if let Some(data) = crate::smart::data_part(package, slide, shape) {
                    let (more, usable) = self.part(data, Self::boxes_of);
                    return ("diagram", usable.then_some("diagrams"), more);
                }
                let Some(held) = shape.path(ns::A, &["graphic", "graphicData"]) else {
                    return ("other", None, more);
                };
                if let Some(table) = held.child(ns::A, "tbl") {
                    let columns = table
                        .child(ns::A, "tblGrid")
                        .map_or(0, |g| g.children_named(ns::A, "gridCol").count());
                    more.insert(
                        "rows".into(),
                        table.children_named(ns::A, "tr").count().into(),
                    );
                    more.insert("columns".into(), columns.into());
                    put(&mut more, "text", text_in(table));
                    return ("table", Some("tables"), more);
                }
                let chart = held
                    .child(ns::C, "chart")
                    .or_else(|| held.child(chartex::NS_CX, "chart"))
                    .and_then(|c| c.attr_ns(ns::R, "id"))
                    .map(|id| package.target(slide, id));
                match chart {
                    Some(part) => {
                        let told = part.map(|p| self.part(p, Self::chart_of));
                        let (more, usable) = told.unwrap_or_default();
                        ("chart", usable.then_some("charts"), more)
                    }
                    None => ("other", None, more),
                }
            }
            _ => ("other", None, more),
        }
    }

    /// Lists the shapes below an element, a group before what it holds.
    /// Shapes that stand there twice, for older programs, are left out: a
    /// change reaches both by the name.
    fn shapes(
        &mut self,
        slide: &str,
        parent: &Element,
        group: Option<&str>,
        depth: usize,
        out: &mut Listed,
    ) {
        for child in parent.elements() {
            if self.late() {
                return;
            }
            if child.is(ns::MC, "AlternateContent") {
                // Most have one form. Of a further one only what has a name
                // of its own is listed.
                for (n, form) in child.children_named(ns::MC, "Choice").enumerate() {
                    if depth < DEPTH {
                        out.further += usize::from(n > 0);
                        self.shapes(slide, form, group, depth + 1, out);
                        out.further -= usize::from(n > 0);
                    }
                }
                continue;
            }
            if !is_shape(child) {
                continue;
            }
            if out.shapes.len() >= MAX_SHAPES || self.room == 0 {
                out.more += count(child, depth);
                continue;
            }
            let known = shape_name(child).is_some_and(|n| out.names.contains(n));
            if known && out.further > 0 {
                continue;
            }
            out.names.extend(shape_name(child).map(str::to_owned));
            let full = shape_name(child).unwrap_or_default();
            let name: String = full.chars().take(MAX_NAME).collect();
            let whole = name.len() == full.len() && !name.is_empty();
            let (kind, word, more) = self.kind(slide, child);
            let mut one = Map::new();
            one.insert("name".into(), name.clone().into());
            one.insert("kind".into(), kind.into());
            if let Some(word) = word.filter(|_| whole) {
                one.insert("change".into(), word.into());
            }
            // Of each kind of placeholder a change fills the first.
            let role = match placeholder(child).filter(|_| child.local() == "sp") {
                Some("title" | "ctrTitle") => Some("title"),
                Some("subTitle") => Some("subtitle"),
                Some("body" | "" | "obj") => Some("body"),
                _ => None,
            };
            if let Some(role) = role.filter(|r| !out.roles.contains(r)) {
                out.roles.push(role);
                // One that takes no text is still the one a change looks at.
                if word.is_some() {
                    one.insert("role".into(), role.into());
                }
            }
            if let Some(group) = group {
                one.insert("group".into(), group.into());
            }
            one.extend(more);
            if !one.contains_key("text") {
                let alt = props(child)
                    .and_then(|p| p.attr("descr"))
                    .unwrap_or_default();
                put(&mut one, "alt", start(alt));
            }
            let one = Value::Object(one);
            self.room = self.room.saturating_sub(weight(&one));
            out.shapes.push(one);
            // A diagram is drawn anew as a whole.
            if kind == "group" && depth < DEPTH {
                self.shapes(slide, child, Some(&name), depth + 1, out);
            }
        }
    }
}

/// The shapes of a slide as they are found.
#[derive(Default)]
struct Listed {
    shapes: Vec<Value>,
    roles: Vec<&'static str>,
    names: BTreeSet<String>,
    /// How many times a further form of something is being looked at.
    further: usize,
    more: usize,
}

/// How many shapes an element is, with those in it.
fn count(e: &Element, depth: usize) -> usize {
    let own = usize::from(is_shape(e));
    let holds = own == 0 || e.local() == "grpSp";
    let below = e
        .elements()
        .filter(|c| is_shape(c) || c.is(ns::MC, "AlternateContent") || c.is(ns::MC, "Choice"));
    if holds && depth < DEPTH {
        own + below.map(|c| count(c, depth + 1)).sum::<usize>()
    } else {
        own
    }
}

/// The first box for a title, which is there whether it is listed or not.
fn title_box(parent: &Element, depth: usize) -> Option<&Element> {
    parent.elements().find_map(|e| {
        if e.is(ns::P, "sp") && matches!(placeholder(e), Some("title" | "ctrTitle")) {
            return Some(e);
        }
        let holds =
            e.is(ns::P, "grpSp") || e.is(ns::MC, "AlternateContent") || e.is(ns::MC, "Choice");
        (holds && depth < DEPTH)
            .then(|| title_box(e, depth + 1))
            .flatten()
    })
}

/// What a presentation holds that `changes` can name, as JSON: the slides
/// with number, title, layout and the beginning of their notes, and of each
/// the shapes with name, kind and the beginning of their text. `change` says
/// with which word of a change a shape is named, `role` that it is what
/// `title`, `subtitle` or `body` fills.
///
/// Files that could not be changed are refused here as well. Texts are cut
/// after [`MAX_TEXT`] characters; `more_shapes` and `more_slides` count what
/// is not listed. What the file says is not to be trusted: whoever hands it
/// to a model hands it over as data.
pub fn inspect(pptx: &[u8], limits: &Limits) -> Result<Value, Failure> {
    let deadline = limits.max_time.map(|t| Instant::now() + t);
    let file = crate::template::read(
        pptx,
        &limits.package,
        true,
        crate::template::Wanted::default(),
        deadline,
    )
    .map_err(failed)?;
    let mut limits = limits.clone();
    limits.package.deadline = limits.package.deadline.or(deadline);
    let mut look = Look {
        file: &file,
        limits: limits.clone(),
        known: BTreeMap::new(),
        room: MAX_BYTES,
    };
    let too_late = || failed(Problem::new("", "the file takes too long to read"));
    let mut slides = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for layout in file.design.masters().flat_map(|m| m.layouts.iter()) {
        let name: String = layout.name.chars().take(MAX_NAME).collect();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut room = MAX_BYTES.saturating_sub(weight(&json!(names)));
    // The names of the layouts, read once for each.
    let mut layouts: BTreeMap<String, String> = BTreeMap::new();
    for (i, part) in file.slides.iter().enumerate() {
        if look.late() {
            return Err(too_late());
        }
        if room == 0 {
            break;
        }
        let root = file.package.xml(part, &limits.package).map_err(|e| {
            if look.late() {
                return too_late();
            }
            failed(Problem::new(
                "",
                format!("slide {} cannot be read: {e}", i + 1),
            ))
        })?;
        let mut listed = Listed::default();
        let mut title = String::new();
        if let Some(tree) = root.path(ns::P, &["cSld", "spTree"]) {
            look.shapes(part, tree, None, 0, &mut listed);
            title = title_box(tree, 0).map(text_in).unwrap_or_default();
        }
        let mut one = Map::new();
        one.insert("slide".into(), (i + 1).into());
        put(&mut one, "title", title);
        let first = |kind: &str| file.package.targets_by_type(part, kind).into_iter().next();
        if let Some(layout) = first(ns::rel::SLIDE_LAYOUT) {
            let name = layouts.entry(layout).or_insert_with_key(|name| {
                let root = file.package.xml(name, &limits.package).ok();
                let name = root
                    .as_ref()
                    .and_then(|r| r.child(ns::P, "cSld")?.attr("name"));
                // As `layout_name` takes it.
                name.unwrap_or_default().chars().take(MAX_NAME).collect()
            });
            put(&mut one, "layout", name.clone());
        }
        if matches!(root.attr("show"), Some("0" | "false")) {
            one.insert("hidden".into(), true.into());
        }
        if let Some(notes) = first(ns::rel::NOTES_SLIDE)
            && let Ok(root) = file.package.xml(&notes, &limits.package)
            && let Some(tree) = root.path(ns::P, &["cSld", "spTree"])
        {
            let said = tree.elements().find(|s| placeholder(s) == Some("body"));
            put(&mut one, "notes", said.map(text_in).unwrap_or_default());
        }
        room = room.saturating_sub(weight(&Value::Object(one.clone())) + 20);
        one.insert("shapes".into(), listed.shapes.into());
        if listed.more > 0 {
            one.insert("more_shapes".into(), listed.more.into());
        }
        slides.push(Value::Object(one));
    }
    // Some of it is missing if the time ran out on the way.
    if look.late() {
        return Err(too_late());
    }
    let more = file.slides.len() - slides.len();
    let mut out = json!({
        "size": {"width": file.design.size.width, "height": file.design.size.height},
        "layouts": names,
        "slides": slides,
    });
    if more > 0 {
        out["more_slides"] = more.into();
    }
    // What the properties of the file say, which "info" can change.
    let mut info = Map::new();
    for (word, said) in crate::pptx::told_properties(&file.package, &limits.package) {
        put(&mut info, word, start(&said));
    }
    if !info.is_empty() {
        out["info"] = info.into();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_and_holds_no_signs_that_steer() {
        assert_eq!(start("  a\n\u{202E}b\u{1b}  c "), "a b c");
        assert_eq!(start(&"ä".repeat(MAX_TEXT)), "ä".repeat(MAX_TEXT));
        let cut = start(&"ä".repeat(MAX_TEXT + 1));
        assert_eq!(cut, format!("{}...", "ä".repeat(MAX_TEXT)));
    }
}
