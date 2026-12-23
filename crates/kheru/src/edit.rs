//! Changes to a presentation that exists: texts, pictures and notes of its
//! slides, slides taken out, moved and added. Whatever a change does not
//! name stays as it is in the file.
//!
//! The file is not trusted: one slide is worked on at a time, and what the
//! changes may add to it is counted.

use crate::layout::NUMBER_SIGN;
use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::chartex;
use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::image::Format;
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::{Attr, Element, Node};

use crate::layout::Builder;
use crate::model::{Change, ChartData, Document, Line, Lines, TableData};
use crate::pptx::{Plan, Slot};
use crate::scene::{Rect, SceneSlide};
use crate::template::{Template, is_small};

/// The most changes in one request.
pub const MAX_CHANGES: usize = 2000;
/// The most texts one change replaces or sets.
pub const MAX_PER_CHANGE: usize = 500;
/// The most paragraphs put into one text box, and the most line breaks.
pub const MAX_LINES: usize = 500;
/// The most places at which the changes of one request replace a text.
pub const MAX_REPLACEMENTS: usize = 200_000;
/// The most elements of formatting that the new text of one request copies
/// from the file.
pub const MAX_ADDED_NODES: usize = 2_000_000;
/// The most elements the format of a paragraph or of a piece of text may
/// have to be carried over to new text. Real ones have a few dozen.
const MAX_FORMAT_NODES: usize = 200;
/// How much text one request looks through for texts to replace: every
/// byte counts once for every text looked for.
const MAX_SCANNED: u64 = 4_000_000_000;

/// What the changes of one request may still add to the file.
pub(crate) struct Budget {
    /// Bytes of text.
    bytes: usize,
    /// Places at which a text is replaced.
    matches: usize,
    /// Elements of formatting copied for new text.
    nodes: usize,
    /// Bytes of text looked through, once for every text looked for.
    scan: u64,
    /// Which of them ran out, if any.
    spent: Option<&'static str>,
}

impl Budget {
    pub(crate) fn new(bytes: usize) -> Self {
        Self {
            bytes,
            matches: MAX_REPLACEMENTS,
            nodes: MAX_ADDED_NODES,
            scan: MAX_SCANNED,
            spent: None,
        }
    }

    /// Whether the work has to stop.
    pub(crate) fn is_spent(&self) -> bool {
        self.spent.is_some()
    }
}

/// Something that stands behind a slide of the file, or at the start.
enum Entry {
    /// A slide of the file, moved here.
    Moved(usize),
    /// A new slide, by the number of its change.
    Added(usize),
}

fn el(local: &str) -> Element {
    Element::new(&format!("a:{local}"), ns::A)
}

/// Which of the usual prefixes a slide declares at its top with their
/// usual meaning. New elements can then use them as they are.
#[derive(Clone, Copy, Default)]
struct Bound {
    a: bool,
    r: bool,
}

impl Bound {
    fn of(root: &Element) -> Self {
        let has = |name: &str, value: &str| {
            root.attrs
                .iter()
                .any(|at| at.name == name && at.value == value)
        };
        Self {
            a: has("xmlns:a", ns::A),
            r: has("xmlns:r", ns::R),
        }
    }
}

/// A new element of the drawing namespace. Where the file does not use
/// the prefix "a" for it, the element says itself what the prefix means.
fn declared(local: &str, bound: Bound) -> Element {
    let mut e = el(local);
    if !bound.a {
        e.attrs.push(Attr {
            name: "xmlns:a".into(),
            ns: None,
            value: ns::A.into(),
        });
    }
    e
}

/// How many elements an element is, with all below it. Long texts within
/// count as further ones.
pub(crate) fn size(e: &Element) -> usize {
    let bytes: usize = e.attrs.iter().map(|a| a.name.len() + a.value.len()).sum();
    1 + bytes / 512
        + e.children
            .iter()
            .map(|n| match n {
                Node::Element(e) => size(e),
                Node::Text(t) => t.len() / 512,
            })
            .sum::<usize>()
}

/// The name of a shape and of what it is: its own element name.
pub(crate) fn shape_name(shape: &Element) -> Option<&str> {
    shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .elements()
        .find(|e| e.local() == "cNvPr")?
        .attr("name")
}

/// What a shape is a placeholder for: its type, "" for a content box.
pub(crate) fn placeholder(shape: &Element) -> Option<&str> {
    let ph = shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .elements()
        .find(|e| e.local() == "nvPr")?
        .child(ns::P, "ph")?;
    Some(ph.attr("type").unwrap_or(""))
}

pub(crate) fn is_shape(e: &Element) -> bool {
    e.ns.as_ref() == ns::P
        && matches!(
            e.local(),
            "sp" | "pic" | "graphicFrame" | "cxnSp" | "grpSp" | "contentPart"
        )
}

/// Calls `f` for every shape of the slide, also those inside groups, until
/// it says it is done. A shape may stand twice, in a newer form and in an
/// older one for programs that do not know the newer: `f` is told which is
/// the older one.
fn each_shape(
    parent: &mut Element,
    older: bool,
    f: &mut dyn FnMut(&mut Element, bool) -> bool,
) -> bool {
    for child in parent.elements_mut() {
        if is_shape(child) && f(child, older) {
            return true;
        }
        if child.is(ns::P, "grpSp") && each_shape(child, older, f) {
            return true;
        }
        if child.is(ns::MC, "AlternateContent") {
            for form in child.elements_mut() {
                let older = older || form.local() == "Fallback";
                if each_shape(form, older, f) {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn tree(root: &mut Element) -> Option<&mut Element> {
    root.child_mut(ns::P, "cSld")?.child_mut(ns::P, "spTree")
}

/// The names of the shapes of a slide, for hints: some of them, cut short.
pub(crate) fn names(root: &mut Element) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(tree) = tree(root) {
        each_shape(tree, false, &mut |s, older| {
            if let Some(n) = shape_name(s)
                && !older
            {
                out.push(n.chars().take(80).collect());
            }
            out.len() >= 200
        });
    }
    out
}

/// Where the texts to replace stand in a text: start, end and which text,
/// from left to right and never one inside another. Where two start at the
/// same place, the one that comes first in `pairs` is taken. What was put
/// in for one text is not searched again for another.
pub(crate) fn matches(
    all: &str,
    pairs: &[(&str, &str)],
    budget: &mut Budget,
) -> Vec<(usize, usize, usize)> {
    let cost = (all.len() as u64).saturating_mul(pairs.len() as u64);
    if cost > budget.scan {
        budget.spent = Some("text to look through");
        return Vec::new();
    }
    budget.scan -= cost;
    let mut next: Vec<Option<usize>> = pairs
        .iter()
        .map(|(old, _)| if old.is_empty() { None } else { all.find(old) })
        .collect();
    let mut out = Vec::new();
    let mut cursor = 0;
    loop {
        let mut best: Option<(usize, usize)> = None;
        for (i, at) in next.iter_mut().enumerate() {
            if at.is_some_and(|pos| pos < cursor) {
                *at = all
                    .get(cursor..)
                    .and_then(|rest| rest.find(pairs[i].0))
                    .map(|pos| pos + cursor);
            }
            if let Some(pos) = *at
                && best.is_none_or(|(b, _)| pos < b)
            {
                best = Some((pos, i));
            }
        }
        let Some((pos, i)) = best else { break };
        if budget.matches == 0 {
            budget.spent = Some("places at which a text is replaced");
            return Vec::new();
        }
        budget.matches -= 1;
        let end = pos + pairs[i].0.len();
        out.push((pos, end, i));
        cursor = end;
    }
    out
}

/// The pieces of text of a paragraph that stand together: a line break or
/// a field parts them. Each is a list of the paragraph's children.
fn stretches(para: &Element) -> Vec<Vec<usize>> {
    let mut stretch: Vec<usize> = Vec::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, node) in para.children.iter().enumerate() {
        match node {
            Node::Element(e)
                if e.is(ns::A, "r")
                    && e.child(ns::A, "t").is_some()
                    && !crate::riders::is_gap(e) =>
            {
                stretch.push(i)
            }
            Node::Element(e) if e.is(ns::A, "pPr") || e.is(ns::A, "endParaRPr") => {}
            Node::Element(_) => out.push(std::mem::take(&mut stretch)),
            Node::Text(_) => {}
        }
    }
    out.push(stretch);
    out.retain(|s| !s.is_empty());
    out
}

/// The text of a stretch, piece by piece.
fn stretch_texts(para: &Element, runs: &[usize]) -> Vec<String> {
    runs.iter()
        .map(|i| match &para.children[*i] {
            Node::Element(r) => r.child(ns::A, "t").map(Element::text).unwrap_or_default(),
            Node::Text(_) => String::new(),
        })
        .collect()
}

/// The most placeholders filled on one slide, and the longest.
const MAX_PLACEHOLDERS: usize = 2000;
const MAX_PLACEHOLDER_BYTES: usize = 1000;
/// Two braces that are meant as text are written with a backslash.
const ESCAPED: &str = "\\{{";

/// Where the placeholders `{{ ... }}` of a text stand: start, end, and
/// whether it is no placeholder but two braces written as text.
fn spans(all: &str) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = all.get(from..).and_then(|r| r.find("{{")).map(|i| i + from) {
        if all[..at].ends_with('\\') {
            out.push((at - 1, at + 2, true));
            from = at + 2;
            continue;
        }
        let Some(end) = all[at..].find("}}").map(|i| i + at + 2) else {
            break;
        };
        // The innermost pair of braces is the placeholder.
        let start = all[at..end].rfind("{{").map_or(at, |i| at + i);
        out.push((start, end, false));
        from = end;
    }
    out
}

const DIAGRAM_DATA: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData";
pub(crate) const DIAGRAM_DRAWING: &str =
    "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";

const DIAGRAM_TYPES: [&str; 2] = [
    "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
    "application/vnd.ms-office.drawingml.diagramDrawing+xml",
];

/// The parts that hold the text of the diagrams (SmartArt) of a slide: what
/// they say, and the drawing PowerPoint made of it last.
fn diagram_parts(package: &Package, slide: &str) -> Vec<String> {
    let mut all: Vec<String> = [DIAGRAM_DATA, DIAGRAM_DRAWING]
        .iter()
        .flat_map(|t| package.targets_by_type(slide, t))
        // A file may call anything a diagram. What is something else, such as
        // another slide, is not changed as one.
        .filter(|name| {
            package.get(name).is_some_and(|p| {
                DIAGRAM_TYPES
                    .iter()
                    .any(|t| p.content_type.eq_ignore_ascii_case(t))
            })
        })
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Takes a part of a slide such as its transition out, also where it stands
/// in two forms. Says whether there was one.
fn take_out(root: &mut Element, name: &str) -> bool {
    let before = root.children.len();
    root.children.retain(|n| match n {
        Node::Element(e) if e.is(ns::MC, "AlternateContent") => !e
            .elements()
            .flat_map(Element::elements)
            .any(|e| e.is(ns::P, name)),
        Node::Element(e) => !e.is(ns::P, name),
        Node::Text(_) => true,
    });
    root.children.len() < before
}

/// Puts sounds into the file, each once, and says how the slide names them.
/// `None` if one cannot be stored, which is reported.
pub(crate) fn store_sounds(
    b: &mut Builder,
    package: &mut Package,
    part: &str,
    clips: BTreeSet<usize>,
    stored: &mut BTreeMap<usize, String>,
    path: &str,
) -> Option<crate::motion::Sounds> {
    let mut sounds = crate::motion::Sounds::new();
    for clip in clips {
        let name = match stored.get(&clip) {
            Some(name) => name.clone(),
            None => {
                let kind = b.clips[clip].info.kind;
                let name = package.free_name("/ppt/media/media", &format!(".{}", kind.extension()));
                let data = b.clips[clip].data.clone();
                if let Err(e) = package.put(&name, kind.content_type(), data) {
                    b.error(path, e.to_string(), None);
                    return None;
                }
                stored.insert(clip, name.clone());
                name
            }
        };
        sounds.insert(clip, package.relate(part, ns::rel::AUDIO, &name));
    }
    Some(sounds)
}

/// The relationships of a slide to the sounds its transition and its
/// effects start.
fn sound_rels(e: &Element, out: &mut Vec<String>, depth: usize) {
    if e.is(ns::P, "snd") || e.is(ns::P, "sndTgt") {
        rels_of(e, out, depth);
    } else if depth < 300 {
        e.elements().for_each(|c| sound_rels(c, out, depth + 1));
    }
}

/// Sets how a slide appears.
fn set_transition(
    root: &mut Element,
    new: Option<&crate::motion::Shift>,
    sounds: &crate::motion::Sounds,
    limits: &kheru_ooxml::Limits,
) {
    take_out(root, "transition");
    let Some(new) = new else { return };
    let mut w = kheru_ooxml::xml::XmlWriter::document();
    let names = [
        ("xmlns:p", ns::P),
        ("xmlns:a", ns::A),
        ("xmlns:r", ns::R),
        ("xmlns:mc", ns::MC),
        ("xmlns:p14", crate::motion::NS_P14),
    ];
    w.start("p:sld");
    for (name, uri) in names {
        w.attr(name, uri);
    }
    crate::motion::write_transition(&mut w, new, sounds);
    w.end();
    let Ok(made) = kheru_ooxml::xml::parse(w.finish().as_bytes(), limits) else {
        return;
    };
    // It stands behind what the slide shows, before the effects.
    let at = root
        .children
        .iter()
        .rposition(
            |n| matches!(n, Node::Element(e) if e.is(ns::P, "cSld") || e.is(ns::P, "clrMapOvr")),
        )
        .map_or(0, |i| i + 1);
    let mut new = Vec::new();
    for node in made.children {
        let Node::Element(mut e) = node else { continue };
        // It says itself what its prefixes mean.
        for (name, uri) in names {
            if !e.attrs.iter().any(|a| a.name == name) {
                e.attrs.push(Attr {
                    name: name.into(),
                    ns: None,
                    value: uri.into(),
                });
            }
        }
        new.push(Node::Element(e));
    }
    root.children.splice(at..at, new);
}

/// The placeholders in the text below an element. Says false if there are
/// more of them, or longer ones, than are filled.
fn placeholders(e: &Element, out: &mut BTreeSet<String>, depth: usize) -> bool {
    if e.is(ns::A, "p") {
        for runs in stretches(e) {
            let all: String = stretch_texts(e, &runs).concat();
            for (start, end, escaped) in spans(&all) {
                if escaped {
                    continue;
                }
                if end - start > MAX_PLACEHOLDER_BYTES
                    || (out.len() >= MAX_PLACEHOLDERS && !out.contains(&all[start..end]))
                {
                    return false;
                }
                out.insert(all[start..end].to_owned());
            }
        }
        return true;
    }
    depth >= 300 || e.elements().all(|c| placeholders(c, out, depth + 1))
}

/// Puts values in place of the placeholders below an element, and two
/// braces in place of escaped ones. Counts the placeholders filled and
/// says whether anything changed.
fn fill_all(
    e: &mut Element,
    values: &BTreeMap<String, String>,
    filled: &mut usize,
    budget: &mut Budget,
    depth: usize,
) -> bool {
    if e.is(ns::A, "p") {
        // Only what stands in this paragraph is looked for in it.
        let mut wanted: BTreeSet<&str> = BTreeSet::new();
        let mut escaped = false;
        let texts: Vec<String> = stretches(e)
            .iter()
            .map(|runs| stretch_texts(e, runs).concat())
            .collect();
        for all in &texts {
            for (start, end, is_escape) in spans(all) {
                if is_escape {
                    escaped = true;
                } else if values.contains_key(&all[start..end]) {
                    wanted.insert(&all[start..end]);
                }
            }
        }
        if wanted.is_empty() && !escaped {
            return false;
        }
        let mut pairs: Vec<(&str, &str)> = wanted
            .iter()
            .filter_map(|w| values.get_key_value(*w))
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let placeholders = pairs.len();
        if escaped {
            pairs.push((ESCAPED, "{{"));
        }
        let mut counts = vec![0; pairs.len()];
        let changed = replace_in_paragraph(e, &pairs, &mut counts, budget);
        *filled += counts[..placeholders].iter().sum::<usize>();
        return changed;
    }
    if depth > 300 || budget.spent.is_some() {
        return false;
    }
    let mut changed = false;
    for child in e.elements_mut() {
        changed |= fill_all(child, values, filled, budget, depth + 1);
    }
    changed
}

/// Replaces texts in one paragraph, also where a text is split over several
/// pieces with different formats: the new text takes the format of the
/// piece the old one began in. Counts in `found` how often each was there.
fn replace_in_paragraph(
    para: &mut Element,
    pairs: &[(&str, &str)],
    found: &mut [usize],
    budget: &mut Budget,
) -> bool {
    // Nothing is found across a line break or a field.
    let mut changed = false;
    for runs in stretches(para) {
        if budget.spent.is_some() {
            break;
        }
        let texts = stretch_texts(para, &runs);
        let all: String = texts.concat();
        let places = matches(&all, pairs, budget);
        if places.is_empty() {
            continue;
        }
        let (mut longer, mut shorter) = (0usize, 0usize);
        for (start, end, i) in &places {
            longer += pairs[*i].1.len();
            shorter += end - start;
        }
        let grows = longer.saturating_sub(shorter);
        if grows > budget.bytes {
            budget.spent = Some("bytes of text");
            break;
        }
        budget.bytes -= grows;

        // Every run keeps what no old text covers; the new text goes where
        // the old one began.
        let mut at = 0;
        let mut lo = 0;
        for (run, text) in runs.iter().zip(&texts) {
            let hi = lo + text.len();
            let mut out = String::new();
            let mut pos = lo;
            while let Some(&(start, end, i)) = places.get(at) {
                if start >= hi {
                    break;
                }
                if start >= lo {
                    out.push_str(&all[pos..start]);
                    out.push_str(pairs[i].1);
                    found[i] += 1;
                }
                pos = pos.max(end.min(hi));
                if end > hi {
                    break;
                }
                at += 1;
            }
            out.push_str(&all[pos..hi]);
            lo = hi;
            if out != *text
                && let Node::Element(r) = &mut para.children[*run]
                && let Some(t) = r.child_mut(ns::A, "t")
            {
                t.children = vec![Node::Text(out)];
            }
        }
        changed = true;
    }
    changed
}

/// Replaces texts in every paragraph below an element. Says whether
/// anything changed.
fn replace_all(
    e: &mut Element,
    pairs: &[(&str, &str)],
    found: &mut [usize],
    budget: &mut Budget,
    depth: usize,
) -> bool {
    if e.is(ns::A, "p") {
        return replace_in_paragraph(e, pairs, found, budget);
    }
    if depth > 300 || budget.spent.is_some() {
        return false;
    }
    let mut changed = false;
    if e.is(ns::MC, "AlternateContent") {
        // The older form holds the same text, with formulas in plain
        // letters. Only what the newer one holds is replaced there too, so
        // that both go on saying the same, and it is counted once.
        let mut here = vec![0; found.len()];
        for form in e.elements_mut().filter(|f| f.local() != "Fallback") {
            changed |= replace_all(form, pairs, &mut here, budget, depth + 1);
        }
        let both: Vec<(&str, &str)> = pairs
            .iter()
            .zip(&here)
            .filter(|(_, n)| **n > 0)
            .map(|(p, _)| *p)
            .collect();
        for (all, n) in found.iter_mut().zip(&here) {
            *all += n;
        }
        if !both.is_empty() {
            let mut again = vec![0; both.len()];
            for form in e.elements_mut().filter(|f| f.local() == "Fallback") {
                changed |= replace_all(form, &both, &mut again, budget, depth + 1);
            }
        }
        return changed;
    }
    for child in e.elements_mut() {
        changed |= replace_all(child, pairs, found, budget, depth + 1);
    }
    changed
}

/// Puts new paragraphs into the text of a shape. The first paragraph and
/// its first piece of text lend their format to all of them. The new text
/// is in the language the request names, if it names one.
fn set_text(
    shape: &mut Element,
    lines: &[Line],
    lang: Option<&str>,
    bound: Bound,
    budget: &mut Budget,
) -> Result<(), &'static str> {
    let Some(body) = shape
        .elements_mut()
        .find(|e| e.local() == "txBody" || e.local() == "txbody")
    else {
        return Err("it holds no text");
    };
    let first = body.child(ns::A, "p");
    let para_props = first.and_then(|p| p.child(ns::A, "pPr"));
    let run_props = first.and_then(|p| {
        p.elements()
            .find(|e| {
                // The gap for an icon has letters nobody sees.
                (e.is(ns::A, "r") || e.is(ns::A, "fld")) && !crate::riders::is_gap(e)
            })
            .and_then(|r| r.child(ns::A, "rPr"))
            .or_else(|| p.child(ns::A, "endParaRPr"))
    });
    let end_props = first.and_then(|p| p.child(ns::A, "endParaRPr"));
    // The format is copied for every paragraph and every piece of text, so
    // a format beyond any real one is not taken.
    if [para_props, run_props, end_props]
        .into_iter()
        .flatten()
        .any(|p| !is_small(p, MAX_FORMAT_NODES))
    {
        return Err("the format of its text is too elaborate to carry over");
    }
    let texts: Vec<String> = lines
        .iter()
        .map(|l| l.text.replace("\r\n", "\n").replace('\r', "\n"))
        .collect();
    let pieces: usize = texts.iter().map(|t| t.split('\n').count()).sum();
    let cost = lines.len().max(1) * (para_props.map_or(0, size) + end_props.map_or(0, size) + 1)
        + pieces * 2 * (run_props.map_or(0, size) + 2);
    if cost > budget.nodes {
        budget.spent = Some("elements of formatting for new text");
        return Err("the changes add more text than a file can hold");
    }
    budget.nodes -= cost;

    let (para_props, end_props) = (para_props.cloned(), end_props.cloned());
    let run_props = run_props.cloned().map(|mut props| {
        props.name = "a:rPr".into();
        // What marked the old text does not belong to the new one.
        props.remove_attr("err");
        props.remove_attr("dirty");
        props
    });
    let (run_props, end_props) = match lang {
        Some(lang) => {
            let mut props = run_props.unwrap_or_else(|| el("rPr"));
            props.set_attr("lang", lang.to_owned());
            let end = end_props.map(|mut e| {
                e.set_attr("lang", lang.to_owned());
                e
            });
            (Some(props), end)
        }
        None => (run_props, end_props),
    };
    let own_level = para_props
        .as_ref()
        .and_then(|p| p.attr("lvl"))
        .and_then(|l| l.parse::<u8>().ok())
        .unwrap_or(0);

    body.children.retain(|n| match n {
        Node::Element(e) => !e.is(ns::A, "p"),
        Node::Text(_) => true,
    });
    for (line, text) in lines.iter().zip(&texts) {
        let mut para = declared("p", bound);
        let level = line.level.min(8);
        match &para_props {
            // The format of the first paragraph fits its own level only.
            Some(props) if level == own_level => para.children.push(Node::Element(props.clone())),
            _ if level > 0 => {
                let mut props = el("pPr");
                props.set_attr("lvl", level.to_string());
                para.children.push(Node::Element(props));
            }
            _ => {}
        }
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                let mut br = el("br");
                br.children.extend(run_props.clone().map(Node::Element));
                para.children.push(Node::Element(br));
            }
            if part.is_empty() {
                continue;
            }
            let mut run = el("r");
            run.children.extend(run_props.clone().map(Node::Element));
            let mut t = el("t");
            t.children.push(Node::Text(part.to_owned()));
            run.children.push(Node::Element(t));
            para.children.push(Node::Element(run));
        }
        para.children.extend(end_props.clone().map(Node::Element));
        body.children.push(Node::Element(para));
    }
    if lines.is_empty() {
        // A text body needs a paragraph, even an empty one.
        let mut para = declared("p", bound);
        para.children.extend(end_props.map(Node::Element));
        body.children.push(Node::Element(para));
    }
    Ok(())
}

/// Text of a box of a diagram, in the format another one has. `root` is
/// where the prefixes are declared that new elements use.
pub(crate) fn with_text(
    mut body: Element,
    text: &str,
    lang: Option<&str>,
    root: &Element,
    budget: &mut Budget,
) -> Result<Element, &'static str> {
    let name = std::mem::replace(&mut body.name, "p:txBody".to_owned());
    let mut holder = Element::new("p:sp", ns::P);
    holder.children.push(Node::Element(body));
    let lines: Vec<Line> = text
        .split('\n')
        .map(|l| Line {
            text: l.to_owned(),
            ..Line::default()
        })
        .collect();
    set_text(&mut holder, &lines, lang, Bound::of(root), budget)?;
    match holder.children.pop() {
        Some(Node::Element(mut body)) => {
            body.name = name;
            Ok(body)
        }
        _ => Err("it holds no text"),
    }
}

/// Whether anything below an element still uses a relationship.
pub(crate) fn uses_rel(e: &Element, rel: &str, depth: usize) -> bool {
    e.attrs
        .iter()
        .any(|a| a.ns.as_deref() == Some(ns::R) && a.value == rel)
        || (depth < 300 && e.elements().any(|c| uses_rel(c, rel, depth + 1)))
}

/// The relationships an element and everything below it use.
pub(crate) fn rels_of(e: &Element, out: &mut Vec<String>, depth: usize) {
    out.extend(
        e.attrs
            .iter()
            .filter(|a| a.ns.as_deref() == Some(ns::R) && !a.value.is_empty())
            .map(|a| a.value.clone()),
    );
    if depth < 300 {
        e.elements().for_each(|c| rels_of(c, out, depth + 1));
    }
}

/// Reports a shape that is not there, with the names that are.
pub(crate) fn no_shape(b: &mut Builder, path: &str, name: &str, slide: usize, known: &[String]) {
    let short: String = name.chars().take(60).collect();
    let hint = match crate::decode::closest(&short, known.iter().map(String::as_str)) {
        Some(c) => format!("did you mean \"{c}\"?"),
        None if known.is_empty() => "the slide has no shapes with names".to_owned(),
        None => {
            let some: Vec<&str> = known.iter().map(String::as_str).take(12).collect();
            format!("the shapes of the slide: {}", some.join(", "))
        }
    };
    b.error(
        path,
        format!("slide {slide} has no shape named \"{short}\""),
        Some(&hint),
    );
}

/// Says that several shapes have the name that was asked for.
pub(crate) fn several(b: &mut Builder, path: &str, name: &str, slide: usize, count: usize) {
    if count > 1 {
        let short: String = name.chars().take(60).collect();
        b.warn(
            path,
            format!("slide {slide} has {count} shapes named \"{short}\"; all of them were changed"),
            Some("give the shapes different names in PowerPoint's selection pane"),
        );
    }
}

/// Checks the lines for a text box and counts them.
fn lines_fit(b: &mut Builder, lines: &Lines, path: &str) -> bool {
    if lines.0.len() > MAX_LINES {
        b.error(
            path,
            format!("a text box takes up to {MAX_LINES} paragraphs"),
            None,
        );
        return false;
    }
    let most = b.limits.max_text_bytes;
    if lines.0.iter().any(|l| l.text.len() > most) {
        b.error(
            path,
            format!("one paragraph is longer than {most} bytes"),
            None,
        );
        return false;
    }
    let breaks: usize = lines
        .0
        .iter()
        .map(|l| {
            l.text
                .bytes()
                .filter(|c| *c == b'\n' || *c == b'\r')
                .count()
        })
        .sum();
    if breaks > MAX_LINES {
        b.error(
            path,
            format!("a text box takes up to {MAX_LINES} line breaks"),
            Some("use paragraphs: one entry of the list for each"),
        );
        return false;
    }
    if lines.0.iter().any(|l| l.level > 8) {
        b.error(path, "list levels go from 0 to 8", None);
        return false;
    }
    let found = lines.0.iter().find_map(|l| crate::markdown::of(&l.text));
    b.tell_markdown(found, path);
    b.count_added(lines.0.len(), lines.0.len() + breaks, path)
}

/// Sets the text of the first placeholder of a kind.
fn set_placeholder(
    root: &mut Element,
    kinds: &[&str],
    lines: &Lines,
    lang: Option<&str>,
    budget: &mut Budget,
) -> Result<(), &'static str> {
    let bound = Bound::of(root);
    let mut result = None;
    let mut name = None;
    if let Some(tree) = tree(root) {
        each_shape(tree, false, &mut |shape, older| {
            let fits =
                shape.is(ns::P, "sp") && placeholder(shape).is_some_and(|t| kinds.contains(&t));
            if fits && result.is_none() {
                name = shape_name(shape).map(str::to_owned);
                result = Some(set_text(shape, &lines.0, lang, bound, budget));
            } else if fits && older && shape_name(shape) == name.as_deref() {
                // The same shape for programs that do not know the newer
                // form, as of a title with a formula.
                if let Err(problem) = set_text(shape, &lines.0, lang, bound, budget) {
                    result = Some(Err(problem));
                }
            }
            false
        });
    }
    result.unwrap_or(Err("there is none on the slide"))
}

/// The relationships of the picture that takes the place of another.
#[derive(Clone, Copy)]
struct NewBlip<'a> {
    /// The bitmap every program shows.
    bitmap: Option<&'a str>,
    /// An SVG.
    svg: Option<&'a str>,
}

/// Puts another picture into a picture shape. The shape keeps its place
/// and size; the picture is cut at the sides so that it is not distorted.
/// The description of the old picture goes; `alt` is the new one.
fn set_picture(
    shape: &mut Element,
    new: NewBlip,
    aspect: f64,
    alt: Option<&str>,
    bound: Bound,
) -> Result<Vec<String>, &'static str> {
    let frame = shape
        .child(ns::P, "spPr")
        .and_then(|p| p.path(ns::A, &["xfrm", "ext"]))
        .and_then(|e| {
            Some((
                e.attr("cx")?.parse::<f64>().ok()?,
                e.attr("cy")?.parse::<f64>().ok()?,
            ))
        })
        .filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0);
    if shape
        .child(ns::P, "blipFill")
        .and_then(|f| f.child(ns::A, "blip"))
        .is_none()
    {
        return Err("it is not a picture");
    }
    if let Some(props) = shape
        .elements_mut()
        .find(|e| e.local() == "nvPicPr")
        .and_then(|nv| nv.elements_mut().find(|e| e.local() == "cNvPr"))
    {
        match alt {
            Some(text) => props.set_attr("descr", text),
            None => props.remove_attr("descr"),
        }
    }
    let Some(fill) = shape.child_mut(ns::P, "blipFill") else {
        return Err("it is not a picture");
    };
    let Some(blip) = fill.child_mut(ns::A, "blip") else {
        return Err("it is not a picture");
    };
    // Whatever belonged to the old picture goes: a link to the file it came
    // from, effects made for it, and a drawing kept beside it.
    let mut old = Vec::new();
    rels_of(blip, &mut old, 0);
    blip.attrs.retain(|at| at.ns.as_deref() != Some(ns::R));
    blip.children.clear();
    // The prefix for relationships is said here, whatever the file calls it.
    let r = if blip
        .attrs
        .iter()
        .any(|at| at.name == "xmlns:r" && at.value != ns::R)
    {
        "rel"
    } else {
        "r"
    };
    let said = blip
        .attrs
        .iter()
        .any(|at| at.name == format!("xmlns:{r}") && at.value == ns::R);
    if !said && !(bound.r && r == "r") {
        blip.attrs.retain(|at| at.name != format!("xmlns:{r}"));
        blip.attrs.push(Attr {
            name: format!("xmlns:{r}"),
            ns: None,
            value: ns::R.into(),
        });
    }
    let embed = |rel: &str| Attr {
        name: format!("{r}:embed"),
        ns: Some(std::sync::Arc::from(ns::R)),
        value: rel.to_owned(),
    };
    blip.attrs.extend(new.bitmap.map(embed));
    if let Some(svg) = new.svg {
        // The names carry their own prefixes, whatever the file calls them.
        let plain = |name: &str, value: &str| Attr {
            name: name.into(),
            ns: None,
            value: value.into(),
        };
        let mut drawing = Element::new("asvg:svgBlip", ns::ASVG);
        drawing.attrs.push(plain("xmlns:asvg", ns::ASVG));
        drawing.attrs.push(embed(svg));
        let mut ext = Element::new("a:ext", ns::A);
        ext.attrs.push(plain("xmlns:a", ns::A));
        ext.attrs
            .push(plain("uri", "{96DAC541-7B7A-43D3-8B79-37D633B846F1}"));
        ext.children.push(Node::Element(drawing));
        let mut list = Element::new("a:extLst", ns::A);
        list.attrs.push(plain("xmlns:a", ns::A));
        list.children.push(Node::Element(ext));
        blip.children.push(Node::Element(list));
    }
    fill.children.retain(|n| match n {
        Node::Element(e) => !e.is(ns::A, "srcRect"),
        Node::Text(_) => true,
    });
    if let Some((w, h)) = frame {
        let shape_aspect = w / h;
        let cut = |share: f64| {
            ((1.0 - share) / 2.0 * 100_000.0)
                .round()
                .clamp(0.0, 49_000.0) as i64
        };
        let (side, top) = if aspect > shape_aspect {
            (cut(shape_aspect / aspect), 0)
        } else {
            (0, cut(aspect / shape_aspect))
        };
        if side > 0 || top > 0 {
            let mut rect = declared("srcRect", bound);
            for (name, value) in [("l", side), ("t", top), ("r", side), ("b", top)] {
                if value > 0 {
                    rect.set_attr(name, value.to_string());
                }
            }
            // The cut stands right behind the picture.
            let at = fill
                .children
                .iter()
                .position(|n| matches!(n, Node::Element(e) if e.is(ns::A, "blip")))
                .map_or(0, |i| i + 1);
            fill.children.insert(at, Node::Element(rect));
        }
    }
    Ok(old)
}

/// The step of a JSON Pointer for a name.
pub(crate) fn step(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

/// The texts one change replaces, checked.
struct Replacing<'c> {
    /// Old and new text, longer old texts first.
    pairs: Vec<(&'c str, &'c str)>,
    /// Where each stands in the JSON.
    paths: Vec<String>,
    /// How often each was found.
    found: Vec<usize>,
}

/// Says which texts to replace also stand in speaker notes, where they are
/// not replaced: somebody who changes a year would not expect the old one
/// there. Slides for which `done` holds get new notes or are gone.
fn tell_of_notes(
    b: &mut Builder<'_>,
    file: &Template,
    parts: &[String],
    origin: &[usize],
    replacing: &[Option<Replacing<'_>>],
    target: &[Option<usize>],
    done: &dyn Fn(usize) -> bool,
) {
    let mut still: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    // A word of advice is not worth more than this.
    let mut scan = MAX_SCANNED / 10;
    for (index, part) in parts.iter().enumerate() {
        let wanted = |k: usize| {
            let here = target[k].is_none_or(|i| i == index);
            replacing[k]
                .as_ref()
                .filter(|r| here && !r.pairs.is_empty())
        };
        if done(index) || !(0..replacing.len()).any(|k| wanted(k).is_some()) {
            continue;
        }
        for name in file
            .package
            .targets_by_type(part, ns::rel::NOTES_SLIDE)
            .iter()
            .take(1)
        {
            if b.spent() {
                return;
            }
            let Ok(root) = file.package.xml(name, &b.limits.package) else {
                continue;
            };
            let mut lines = Vec::new();
            paragraphs(&root, &mut lines, 0);
            for (k, usable) in (0..replacing.len()).filter_map(|k| Some((k, wanted(k)?))) {
                for (n, (old, _)) in usable.pairs.iter().enumerate() {
                    let cost: usize = lines.iter().map(|l| l.len() + 1).sum();
                    let Some(left) = scan.checked_sub(cost as u64) else {
                        return;
                    };
                    scan = left;
                    if lines.iter().any(|l| l.contains(old)) {
                        still.entry((k, n)).or_default().push(origin[index]);
                    }
                }
            }
        }
    }
    for ((k, n), slides) in still {
        let Some(usable) = &replacing[k] else {
            continue;
        };
        let short: String = usable.pairs[n].0.chars().take(60).collect();
        let first: Vec<String> = slides.iter().take(8).map(usize::to_string).collect();
        b.warn(
            &usable.paths[n],
            format!(
                "\"{short}\" stays in the speaker notes of slide {}{}",
                first.join(", "),
                if slides.len() > first.len() {
                    " and others"
                } else {
                    ""
                }
            ),
            Some("\"replace\" does not reach notes; give a slide new ones with \"notes\""),
        );
    }
}

/// A text with a part of it exchanged where that stands as whole words; "e"
/// within "Report" is not what somebody means who replaces it on a slide.
/// `None` if it stands nowhere so.
fn with_words_replaced(text: &str, old: &str, new: &str) -> Option<String> {
    // Scripts from there on, such as Chinese, put no space between words.
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && c < '\u{2E80}');
    let (first, last) = (letter(old.chars().next()), letter(old.chars().last()));
    let mut out = String::new();
    let mut done = 0;
    for (at, _) in text.match_indices(old) {
        let end = at + old.len();
        if first && letter(text[..at].chars().last()) || last && letter(text[end..].chars().next())
        {
            continue;
        }
        out.push_str(&text[done..at]);
        out.push_str(new);
        done = end;
    }
    (done > 0).then(|| out + &text[done..])
}

/// Says which texts to replace also stand in the title or in another of the
/// properties of the file, which nobody sees on a slide.
fn tell_of_properties(
    b: &mut Builder<'_>,
    package: &Package,
    info: &crate::model::Info,
    replacing: &[Option<Replacing<'_>>],
) {
    for (word, said) in crate::pptx::told_properties(package, &b.limits.package) {
        let given = match word {
            "title" => info.title.is_some(),
            "subject" => info.subject.is_some(),
            _ => !info.keywords.0.is_empty(),
        };
        // Nobody writes a longer one, and each text to replace looks through it.
        if given || said.len() > 1000 {
            continue;
        }
        let found = replacing.iter().flatten().flat_map(|r| {
            let pairs = r.pairs.iter().zip(&r.paths);
            pairs.filter_map(|((old, new), path)| {
                Some((old, path, with_words_replaced(&said, old, new)?))
            })
        });
        // The longest says best what is meant.
        let Some((_, path, better)) = found.max_by_key(|(old, ..)| old.len()) else {
            continue;
        };
        let short = |s: &str| s.chars().take(60).collect::<String>();
        let better = if better.chars().count() <= 200 {
            serde_json::json!({"info": {word: better}}).to_string()
        } else {
            format!("\"info\": {{\"{word}\": ...}}")
        };
        b.warn(
            path,
            format!(
                "the {word} in the properties of the file still says \"{}\"",
                short(&said)
            ),
            Some(&format!("change it as well with {better}")),
        );
    }
}

/// The text of every paragraph.
pub(crate) fn paragraphs(e: &Element, out: &mut Vec<String>, depth: usize) {
    if e.is(ns::A, "p") {
        out.extend(
            stretches(e)
                .iter()
                .map(|runs| stretch_texts(e, runs).concat()),
        );
    } else if depth < 300 {
        for child in e.elements() {
            paragraphs(child, out, depth + 1);
        }
    }
}

/// How many slides around an added one are looked at for a footer.
const FOOTERS_AROUND: usize = 50;
/// The longest text taken over from a footer, in characters.
const MAX_FOOTER: usize = 500;

/// What stands at the bottom of a slide of the file.
#[derive(Clone)]
struct Foot {
    text: Option<String>,
    number: bool,
    /// The date, and the kind of field if PowerPoint keeps it up to date.
    date: Option<(String, Option<&'static str>)>,
}

impl Foot {
    /// Reads it, with the texts to be replaced; nothing if there is none.
    fn of(mut root: Element, pairs: &[(&str, &str)]) -> Option<Self> {
        let mut foot = Self {
            text: None,
            number: false,
            date: None,
        };
        each_shape(tree(&mut root)?, false, &mut |shape, older| {
            let kind = placeholder(shape).unwrap_or_default().to_owned();
            if older || !matches!(kind.as_str(), "ftr" | "dt" | "sldNum") {
                return false;
            }
            if kind == "sldNum" {
                foot.number = true;
                return false;
            }
            if !pairs.is_empty() {
                let mut found = vec![0; pairs.len()];
                let mut budget = Budget::new(1 << 16);
                budget.scan = 1 << 24;
                replace_all(shape, pairs, &mut found, &mut budget, 0);
            }
            let mut words = Words::default();
            words.read(shape, 0);
            let text: String = words.text.trim().chars().take(MAX_FOOTER).collect();
            if kind == "dt" {
                let date = match words.field.filter(|_| !words.other) {
                    // A field that has shown nothing yet is one, too.
                    Some(kind) if text.is_empty() => (" ".to_owned(), Some(kind)),
                    Some(kind) => (text, Some(kind)),
                    None => (text.replace(NUMBER_SIGN, ""), None),
                };
                if !date.0.is_empty() {
                    foot.date.get_or_insert(date);
                }
            } else if !text.is_empty() {
                foot.text.get_or_insert(text);
            }
            false
        });
        (foot.text.is_some() || foot.number || foot.date.is_some()).then_some(foot)
    }
}

/// What a line at the bottom of a slide says.
#[derive(Default)]
struct Words {
    /// All of it, with [`NUMBER_SIGN`] for the number of the slide.
    text: String,
    /// The kind of the first field with a date.
    field: Option<&'static str>,
    /// Whether there is anything but that field.
    other: bool,
}

impl Words {
    fn read(&mut self, e: &Element, depth: usize) {
        const KINDS: [&str; 15] = [
            "datetime",
            "datetimeFigureOut",
            "datetime1",
            "datetime2",
            "datetime3",
            "datetime4",
            "datetime5",
            "datetime6",
            "datetime7",
            "datetime8",
            "datetime9",
            "datetime10",
            "datetime11",
            "datetime12",
            "datetime13",
        ];
        if depth > 300 {
            return;
        }
        if e.is(ns::A, "p") && !self.text.is_empty() {
            self.text.push(' ');
        }
        let field = e.is(ns::A, "fld");
        if !field && !e.is(ns::A, "r") {
            if e.is(ns::A, "br") {
                self.text.push(' ');
            }
            for child in e.elements() {
                self.read(child, depth + 1);
            }
            return;
        }
        if field && e.attr("type") == Some("slidenum") {
            self.text.push(NUMBER_SIGN);
            self.other = true;
            return;
        }
        let shown = e.child(ns::A, "t").map(Element::text).unwrap_or_default();
        match KINDS.iter().find(|k| field && e.attr("type") == Some(**k)) {
            Some(kind) if self.field.is_none() => self.field = Some(kind),
            _ => self.other |= !shown.trim().is_empty(),
        }
        self.text
            .extend(shown.chars().filter(|c| *c != NUMBER_SIGN));
    }
}

/// What is asked of the placeholders of a slide.
struct Filling {
    /// Where the first change that asks for it is, if one does.
    at: Option<String>,
    /// The values the changes bring along.
    own: BTreeMap<String, serde_json::Value>,
}

impl Filling {
    fn of(changes: &[crate::model::Change], which: &[usize]) -> Self {
        Self {
            at: which.first().map(|k| format!("/changes/{k}/fill")),
            own: which
                .iter()
                .flat_map(|k| &changes[*k].with)
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        }
    }

    /// Fills the placeholders in the texts of a slide or diagram. Says
    /// whether it was changed, and how many were filled.
    fn fill(
        &self,
        b: &mut Builder,
        root: &mut Element,
        n: usize,
        budget: &mut Budget,
    ) -> (bool, usize) {
        let mut count = 0;
        let mut changed = false;
        let Some(at) = &self.at else {
            return (false, 0);
        };
        let Some(mut filler) = b.values.take() else {
            return (false, 0);
        };
        let mut found = BTreeSet::new();
        if placeholders(root, &mut found, 0) {
            let found: Vec<String> = found.into_iter().collect();
            let own: Vec<(&str, &serde_json::Value)> = self
                .own
                .iter()
                .map(|(name, value)| (name.as_str(), value))
                .collect();
            let mut texts = Vec::with_capacity(found.len());
            let mut wrong = Vec::new();
            for text in &found {
                match filler.sentence(text, "", &own) {
                    Ok(t) => texts.push(t),
                    Err(problems) => {
                        wrong.extend(problems.into_iter().map(|p| (text, p)));
                        if wrong.len() >= 20 {
                            break;
                        }
                    }
                }
            }
            let outcome = if wrong.is_empty() {
                Ok(texts)
            } else {
                Err(wrong)
            };
            match outcome {
                Ok(texts) => {
                    // A value with a line end stays within its line.
                    let values: BTreeMap<String, String> = found
                        .into_iter()
                        .zip(texts.into_iter().map(|t| t.replace(['\n', '\r'], " ")))
                        .collect();
                    changed = fill_all(root, &values, &mut count, budget, 0);
                }
                Err(problems) => {
                    for (text, p) in problems.into_iter().take(20) {
                        let short: String = text.chars().take(80).collect();
                        let message = format!("slide {n}, {short}: {}", p.message);
                        b.error(at, message, p.hint.as_deref());
                    }
                }
            }
        } else {
            b.error(
                at,
                format!(
                    "slide {n} holds more than {MAX_PLACEHOLDERS} placeholders, or one longer than {MAX_PLACEHOLDER_BYTES} bytes"
                ),
                Some("write \\{{ for two braces that are meant as text"),
            );
        }
        b.values = Some(filler);
        (changed, count)
    }
}

/// Puts the text of a diagram back into the file. Where another slide shows
/// the same diagram, this one gets its own.
pub(crate) fn put_diagram(
    package: &mut Package,
    slide: &str,
    name: &str,
    diagram: Element,
    charts: &mut Charts,
    limits: &crate::Limits,
) -> Result<(), String> {
    let mut name = name.to_owned();
    if charts.shared(package, &name) {
        let new = copy_part(
            package,
            &name,
            &mut BTreeMap::new(),
            &mut charts.copied,
            limits,
            0,
        )?;
        let target = kheru_ooxml::opc::relative(slide, &new);
        let ids: BTreeSet<String> = package
            .rels(slide)
            .into_iter()
            .flat_map(|r| r.iter())
            .filter(|r| !r.external && package.target(slide, &r.id).as_deref() == Some(&*name))
            .map(|r| r.id.clone())
            .collect();
        for r in package
            .rels_mut(slide)
            .iter_mut()
            .filter(|r| ids.contains(&r.id))
        {
            r.target.clone_from(&target);
        }
        name = new;
    }
    let kind = package
        .get(&name)
        .map(|p| p.content_type.clone())
        .unwrap_or_default();
    let xml = diagram.to_document();
    drop(diagram);
    kheru_ooxml::xml::parse(xml.as_bytes(), &limits.package)
        .and_then(|_| package.put_xml(&name, &kind, xml))
        .map_err(|e| e.to_string())
}

/// Where charts and the texts of diagrams are kept: how many places of the
/// file show each one.
#[derive(Default)]
pub(crate) struct Charts {
    uses: Option<BTreeMap<String, usize>>,
    /// Bytes copied so that a chart can change alone.
    copied: u64,
    /// Whether a cell of a workbook counts values. Copies of a slide hold
    /// the same workbook, which is unpacked only once.
    counted: BTreeMap<(usize, u64, String), bool>,
}

impl Charts {
    fn counts(&mut self, book: &[u8], cell: &str, limits: &kheru_ooxml::Limits) -> bool {
        use std::hash::{DefaultHasher, Hasher};
        let mut hash = DefaultHasher::new();
        hash.write(book);
        *self
            .counted
            .entry((book.len(), hash.finish(), cell.to_owned()))
            .or_insert_with(|| crate::rework::counts(book, cell, limits))
    }

    /// Takes one use away from a chart and says whether others stay. What
    /// is shown elsewhere must not change with it.
    fn shared(&mut self, package: &Package, chart: &str) -> bool {
        let uses = self.uses.get_or_insert_with(|| {
            let mut uses: BTreeMap<String, usize> = BTreeMap::new();
            for name in package.names() {
                // A diagram a slide names twice is still shown by one slide.
                let mut diagrams = BTreeSet::new();
                for rel in package.rels(name).into_iter().flat_map(|r| r.iter()) {
                    if rel.external {
                        continue;
                    }
                    let diagram = [DIAGRAM_DATA, DIAGRAM_DRAWING].contains(&rel.rel_type.as_str());
                    if let Some(target) = package.target(name, &rel.id)
                        && package.get(&target).is_some_and(|p| {
                            diagram
                                || p.content_type == ns::ct::CHART
                                || p.content_type == chartex::CT
                        })
                        && (!diagram || diagrams.insert(target.clone()))
                    {
                        *uses.entry(target).or_default() += 1;
                    }
                }
            }
            uses
        });
        match uses.get_mut(chart) {
            Some(n) if *n > 1 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }
}

/// What a copy of a slide shares with the slide: the layout, pictures,
/// sounds and films, and other slides it links to. Everything else, such as
/// charts with their data and notes, gets a copy of its own.
fn is_shared(rel_type: &str) -> bool {
    matches!(
        rel_type.rsplit('/').next(),
        Some(
            "slideLayout"
                | "slideMaster"
                | "notesMaster"
                | "theme"
                | "themeOverride"
                | "slide"
                | "image"
                | "media"
                | "video"
                | "audio"
                | "track"
                | "hyperlink"
                | "font"
        )
    )
}

fn is_comments(rel_type: &str) -> bool {
    rel_type.rsplit('/').next() == Some("comments")
}

/// Whether something in an element uses one of the relationships.
fn uses_one_of(e: &Element, ids: &std::collections::HashSet<String>, depth: usize) -> bool {
    e.attrs
        .iter()
        .any(|a| a.ns.as_deref() == Some(ns::R) && ids.contains(&a.value))
        || depth < 300 && e.elements().any(|c| uses_one_of(c, ids, depth + 1))
}

/// Takes out extensions with nothing in them, and lists without extensions.
fn drop_empty_ext(root: &mut Element) {
    let bare = |n: &Node, name: &str| matches!(n, Node::Element(e) if e.is(ns::P, name) && e.elements().next().is_none());
    for list in root.elements_mut().filter(|e| e.is(ns::P, "extLst")) {
        list.children.retain(|n| !bare(n, "ext"));
    }
    root.children.retain(|n| !bare(n, "extLst"));
}

/// Copies a part with everything that belongs to it alone. `seen` holds
/// what was copied already, by its old name.
fn copy_part(
    package: &mut Package,
    part: &str,
    seen: &mut BTreeMap<String, String>,
    copied: &mut u64,
    limits: &crate::Limits,
    depth: usize,
) -> Result<String, String> {
    if let Some(new) = seen.get(part) {
        return Ok(new.clone());
    }
    let Some(old) = package.get(part) else {
        return Err(format!("{part} is missing"));
    };
    let rels_bytes: usize = package.rels(part).map_or(0, |rels| {
        rels.iter()
            .map(|r| r.id.len() + r.rel_type.len() + r.target.len() + 50)
            .sum()
    });
    *copied = copied.saturating_add((old.data.len() + rels_bytes) as u64);
    if package.len() >= limits.package.max_entries {
        return Err(format!(
            "the file gets more than {} parts",
            limits.package.max_entries
        ));
    }
    if *copied > limits.max_media_bytes {
        return Err(format!(
            "all copies together are larger than {} bytes",
            limits.max_media_bytes
        ));
    }
    if depth > 8 || seen.len() > 1000 {
        return Err("too much hangs on it".into());
    }
    let (kind, mut data) = (old.content_type.clone(), old.data.clone());
    // Comments belong to the slide they were written on.
    let comments: std::collections::HashSet<String> = package
        .rels(part)
        .into_iter()
        .flat_map(|r| r.iter())
        .filter(|r| is_comments(&r.rel_type))
        .map(|r| r.id.clone())
        .collect();
    if !comments.is_empty() {
        // Newer ones are also named within the slide.
        let mut root = package
            .xml(part, &limits.package)
            .map_err(|e| e.to_string())?;
        if uses_one_of(&root, &comments, 0) {
            crate::pptx::drop_users(&mut root, &comments, 0);
            drop_empty_ext(&mut root);
            data = root.to_document().into_bytes();
        }
    }
    let name_at = part.rfind('/').map_or(0, |i| i + 1);
    let dot = part[name_at..]
        .rfind('.')
        .map_or(part.len(), |i| name_at + i);
    let (stem, suffix) = part.split_at(dot);
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let new = package.free_name(stem, suffix);
    package.put(&new, &kind, data).map_err(|e| e.to_string())?;
    seen.insert(part.to_owned(), new.clone());
    // The copy lies in the same folder, so what it shares is found by the
    // same addresses, and its references keep their names.
    let mut rels = package.rels(part).cloned().unwrap_or_default();
    rels.retain(|r| !is_comments(&r.rel_type));
    let own: Vec<String> = rels
        .iter()
        .filter(|r| !r.external && !is_shared(&r.rel_type))
        .map(|r| r.id.clone())
        .collect();
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    for id in own {
        let Some(target) = package.target(part, &id) else {
            continue;
        };
        if !package.contains(&target) {
            continue;
        }
        let copy = copy_part(package, &target, seen, copied, limits, depth + 1)?;
        moved.insert(id, kheru_ooxml::opc::relative(&new, &copy));
    }
    // Notes know their slide; those of a copy know the copy.
    for rel in rels.iter_mut() {
        if let Some(target) = moved.remove(&rel.id) {
            rel.target = target;
        } else if rel.rel_type == ns::rel::SLIDE
            && let Some(slide) = package
                .target(part, &rel.id)
                .and_then(|t| seen.get(&t).cloned())
        {
            rel.target = kheru_ooxml::opc::relative(&new, &slide);
        }
    }
    *package.rels_mut(&new) = rels;
    Ok(new)
}

/// Adds a copy of a slide to the file and says the name of its part.
fn copy_slide(
    file: &mut Template,
    index: usize,
    copied: &mut u64,
    limits: &crate::Limits,
) -> Result<String, String> {
    let part = file.slides[index].clone();
    let mut seen = BTreeMap::new();
    let new = copy_part(&mut file.package, &part, &mut seen, copied, limits, 0)?;
    let presentation = file.presentation.clone();
    file.package.relate(&presentation, ns::rel::SLIDE, &new);
    Ok(new)
}

/// Sets or keeps the description of a shape. Says whether the old one stays
/// although what it describes has changed.
fn describe(shape: &mut Element, alt: Option<&str>) -> bool {
    let Some(props) = shape
        .elements_mut()
        .find(|e| e.local().starts_with("nv"))
        .and_then(|nv| nv.elements_mut().find(|e| e.local() == "cNvPr"))
    else {
        return false;
    };
    match alt {
        Some(text) => {
            props.set_attr("descr", text);
            false
        }
        None => props.attr("descr").is_some_and(|d| !d.trim().is_empty()),
    }
}

/// The description of a chart or table, checked.
fn alt_fits(b: &mut Builder, alt: Option<&String>, path: &str) -> bool {
    let fits = alt.is_none_or(|a| a.len() <= 4000);
    if !fits {
        b.error(
            &format!("{path}/alt"),
            "a description has up to 4000 bytes",
            None,
        );
    }
    fits
}

fn still_described(b: &mut Builder, path: &str, what: &str) {
    b.warn(
        path,
        format!("the description of the {what} stays as it was; it may name the old content"),
        Some("give a new one as \"alt\""),
    );
}

/// Where a sunburst or a treemap stands on a slide.
struct TreePlace {
    rel: String,
    /// The number of its shape.
    id: String,
    frame: Rect,
    alt: Option<String>,
}

/// The charts of this name that are written in the form of 2016.
fn trees(parent: &Element, name: &str, out: &mut Vec<TreePlace>, depth: usize) {
    for child in parent.elements() {
        if depth < 300
            && (child.is(ns::P, "grpSp")
                || child.is(ns::MC, "AlternateContent")
                || child.is(ns::MC, "Choice"))
        {
            trees(child, name, out, depth + 1);
        }
        if !child.is(ns::P, "graphicFrame") {
            continue;
        }
        let Some(rel) = child
            .path(ns::A, &["graphic", "graphicData"])
            .and_then(|g| g.child(chartex::NS_CX, "chart"))
            .and_then(|c| c.attr_ns(ns::R, "id"))
        else {
            continue;
        };
        let Some(props) = child.path(ns::P, &["nvGraphicFramePr", "cNvPr"]) else {
            continue;
        };
        if props.attr("name") != Some(name) {
            continue;
        }
        let place = |tag: &str, key: &str| -> f64 {
            child
                .child(ns::P, "xfrm")
                .and_then(|x| x.child(ns::A, tag))
                .and_then(|e| e.attr(key))
                .and_then(|v| v.parse::<i32>().ok())
                .map_or(0.0, |v| f64::from(v) / 12_700.0)
        };
        out.push(TreePlace {
            rel: rel.to_owned(),
            id: props.attr("id").unwrap_or("2").to_owned(),
            frame: Rect::new(
                place("off", "x"),
                place("off", "y"),
                place("ext", "cx").max(1.0),
                place("ext", "cy").max(1.0),
            ),
            alt: props.attr("descr").map(str::to_owned),
        });
    }
}

/// Puts another drawing beside a chart, for programs
/// that do not know its kind, and gives the chart another relationship.
fn redraw(
    parent: &mut Element,
    place: &TreePlace,
    new: Option<&str>,
    group: &Element,
    depth: usize,
) {
    for child in parent.elements_mut() {
        if depth >= 300 {
            return;
        }
        if child.is(ns::P, "grpSp") {
            redraw(child, place, new, group, depth + 1);
        }
        let mut chart = None;
        if child.is(ns::MC, "AlternateContent") {
            chart = child.child_mut(ns::MC, "Choice");
        } else if child.is(ns::P, "graphicFrame") {
            chart = Some(&mut *child);
        }
        let frame = match chart {
            Some(c) if c.is(ns::MC, "Choice") => c.child_mut(ns::P, "graphicFrame"),
            other => other,
        };
        let same = |f: &&mut Element| {
            f.path(ns::P, &["nvGraphicFramePr", "cNvPr"])
                .and_then(|p| p.attr("id"))
                == Some(&place.id)
        };
        let Some(id) = frame
            .filter(same)
            .and_then(|f| f.child_mut(ns::A, "graphic"))
            .and_then(|g| g.child_mut(ns::A, "graphicData"))
            .and_then(|g| g.child_mut(chartex::NS_CX, "chart"))
            .and_then(|c| {
                c.attrs
                    .iter_mut()
                    .find(|a| a.ns.as_deref() == Some(ns::R) && a.value == place.rel)
            })
        else {
            continue;
        };
        if let Some(new) = new {
            new.clone_into(&mut id.value);
        }
        if let Some(other) = child.child_mut(ns::MC, "Fallback") {
            other.children = vec![Node::Element(group.clone())];
        }
    }
}

/// Puts new data into the sunbursts and treemaps of this name.
#[allow(clippy::too_many_arguments)]
fn set_trees(
    b: &mut Builder,
    file: &mut Template,
    slide: &str,
    root: &mut Element,
    (name, n, places): (&str, usize, Vec<TreePlace>),
    data: &ChartData,
    charts: &mut Charts,
    path: &str,
) -> bool {
    let shapes = places.len();
    let mut stale = false;
    for place in places {
        if b.spent() {
            return false;
        }
        stale |= data.alt.is_none() && place.alt.as_deref().is_some_and(|a| !a.trim().is_empty());
        if let Err((at, message, hint)) = set_one_tree(
            b,
            &mut file.package,
            slide,
            root,
            &place,
            name,
            data,
            charts,
            path,
        ) {
            // What was wrong with the data is told already.
            if !message.is_empty() {
                b.error(&format!("{path}{at}"), message, hint);
            }
            return false;
        }
    }
    several(b, path, name, n, shapes);
    if let Some(tree) = tree(root) {
        each_shape(tree, false, &mut |shape, _| {
            if shape_name(shape) == Some(name) && data.alt.is_some() {
                describe(shape, data.alt.as_deref());
            }
            false
        });
    }
    if stale {
        still_described(b, path, "chart");
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn set_one_tree(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    root: &mut Element,
    place: &TreePlace,
    name: &str,
    data: &ChartData,
    charts: &mut Charts,
    path: &str,
) -> Result<(), crate::rework::Wrong> {
    let fail = |message: String| (String::new(), message, None);
    let Some(mut part) = package
        .target(slide, &place.rel)
        .filter(|t| package.contains(t))
    else {
        return Err(fail("the chart is missing in the file".into()));
    };
    let mut chart = package
        .xml(&part, &b.limits.package)
        .map_err(|e| fail(format!("the chart cannot be read: {e}")))?;
    let old = crate::retree::read(&chart, b.limits.max_chart_points);
    let rows = match (&old, data.series.is_some() || data.categories.is_some()) {
        (Some(_), true) => {
            return Err((
                if data.series.is_some() {
                    "/series"
                } else {
                    "/categories"
                }
                .into(),
                "the chart is made of parts within parts".into(),
                Some("give its new data as \"tree\""),
            ));
        }
        (None, given) => {
            let mut rows = crate::retree::rows(&chart, b.limits.max_chart_points)?;
            if data.tree.is_some() {
                return Err((
                    "/tree".into(),
                    "the chart is no sunburst and no treemap".into(),
                    Some("give its new data as \"categories\" and \"series\""),
                ));
            }
            if given {
                let most = crate::rework::Most {
                    points: b.limits.max_chart_points,
                    series: b.limits.max_chart_series,
                    label: b.limits.max_chart_label_chars,
                };
                rows.update(data, &most)?;
            }
            given.then_some(rows)
        }
        _ => None,
    };
    if let Some(title) = &data.title {
        crate::retree::set_title(&mut chart, title)?;
    }
    // The chart as Kheru would make it anew: the drawing beside it.
    let title = crate::retree::title(&chart);
    let e = match (&old, &data.tree, &rows) {
        (Some(old), Some(tree), _) => Some(old.element(tree, title.as_deref())),
        (_, _, Some(rows)) => Some(rows.element(title)),
        _ => None,
    };
    let mut drawn = None;
    let mut made = None;
    if let Some(e) = e {
        let ink = old.as_ref().and_then(|o| o.ink);
        let ink = ink.unwrap_or(Color::scheme(SchemeColor::Tx1));
        // The lines between the parts have the colour behind the chart.
        let (ground, usual) = (b.ground, b.design);
        b.design = usual.as_mapped(root);
        if let Some(c) = old.as_ref().and_then(|o| o.separator) {
            b.ground = Some(b.design.rgb(&c));
        }
        let mut out = Vec::new();
        let before = b.errors.len();
        match &old {
            Some(old) => {
                let kept = crate::tree::Kept {
                    taken: old.taken(),
                    colors: old.colors.clone(),
                };
                b.tree(&e, (place.frame, ink), &kept, path, &mut out);
            }
            None => b.chart(&e, place.frame, ink, path, None, &mut out),
        }
        (b.ground, b.design) = (ground, usual);
        let Some(mut shape) = out.pop().filter(|_| b.errors.len() == before) else {
            return Err(fail(String::new()));
        };
        made = shape.chart.take();
        shape.name = name.to_owned();
        shape.named = true;
        shape.alt = data.alt.clone().or_else(|| place.alt.clone());
        let mut most = 0;
        root.walk(&mut |e| {
            if e.local() == "cNvPr" {
                let id = e.attr("id").and_then(|i| i.parse::<u32>().ok());
                most = most.max(id.unwrap_or(0));
            }
        });
        let holder = crate::pptx::drawing(
            package,
            slide,
            &[shape],
            &b.media,
            most.min(1 << 30) + 1,
            b.design,
            b.lang.as_deref(),
            &b.limits.package,
        )
        .map_err(|e| fail(format!("the chart cannot be drawn: {e}")))?;
        let mut group = holder
            .elements()
            .next()
            .cloned()
            .ok_or_else(|| fail("the chart cannot be drawn".into()))?;
        // Both forms are one shape.
        if let Some(props) = group
            .elements_mut()
            .find(|e| e.local().starts_with("nv"))
            .and_then(|e| e.child_mut(ns::P, "cNvPr"))
        {
            props.set_attr("id", place.id.clone());
        }
        drawn = Some(group);
    }
    let mut seen = 0;
    if let Some(tree) = tree(root) {
        let mut all = Vec::new();
        tree.walk(&mut |e| {
            if e.is(chartex::NS_CX, "chart") && e.attr_ns(ns::R, "id") == Some(&place.rel) {
                all.push(());
            }
        });
        seen = all.len();
    }
    let new = own_part(
        b,
        package,
        slide,
        (&place.rel, seen < 2),
        chartex::REL,
        &mut part,
        charts,
    )
    .map_err(fail)?;
    if let Some(rows) = &rows {
        b.chart_points = b.chart_points.saturating_add(rows.points());
    }
    if drawn.is_some() {
        // The workbook is new, as the old one may hold anything.
        let name = package.free_name("/ppt/embeddings/Microsoft_Excel_Sheet", ".xlsx");
        package
            .put(&name, ns::ct::XLSX, Vec::new())
            .map_err(|e| fail(e.to_string()))?;
        let id = package.relate(&part, ns::rel::PACKAGE, &name);
        let book = match (&old, &made, &rows) {
            (Some(old), Some(new), _) => {
                let (new, book) = crate::retree::parts_of(new, &b.limits.package).map_err(fail)?;
                crate::retree::put(&mut chart, old, &new, &id)?;
                book
            }
            (_, _, Some(rows)) => rows.put(&mut chart, &id).map_err(fail)?,
            _ => return Err(fail("the chart cannot be read".into())),
        };
        package
            .put(&name, ns::ct::XLSX, book)
            .map_err(|e| fail(e.to_string()))?;
        drop_books(package, &part, &id, None);
    }
    if let Some(group) = &drawn
        && let Some(tree) = tree(root)
    {
        let before = rels_of_drawings(tree);
        redraw(tree, place, new.as_deref(), group, 0);
        // The picture of the old chart goes with it, or a chart that stood
        // there for it.
        let gone: Vec<String> = before
            .into_iter()
            .filter(|id| !uses_rel(root, id, 0))
            .collect();
        package.rels_mut(slide).retain(|r| !gone.contains(&r.id));
    }
    let xml = chart.to_document();
    kheru_ooxml::xml::parse(xml.as_bytes(), &b.limits.package)
        .and_then(|_| package.put_xml(&part, chartex::CT, xml))
        .map_err(|e| fail(format!("the chart cannot be written: {e}")))
}

/// The relationships of all pictures and older charts of a slide.
fn rels_of_drawings(tree: &Element) -> Vec<String> {
    let mut out = Vec::new();
    tree.walk(&mut |e| {
        let key = if e.is(ns::A, "blip") {
            "embed"
        } else if e.is(ns::C, "chart") {
            "id"
        } else {
            return;
        };
        out.extend(e.attr_ns(ns::R, key).map(str::to_owned));
    });
    out
}

/// Puts new data into the charts of this name on a slide. Says whether the
/// slide itself has changed.
#[allow(clippy::too_many_arguments)]
fn set_chart(
    b: &mut Builder,
    file: &mut Template,
    slide: &str,
    root: &mut Element,
    (name, n): (&str, usize),
    data: &ChartData,
    charts: &mut Charts,
    path: &str,
) -> bool {
    if !alt_fits(b, data.alt.as_ref(), path) {
        return false;
    }
    if data.title.as_ref().is_some_and(|t| t.len() > 4000) {
        b.error(
            &format!("{path}/title"),
            "a title has up to 4000 bytes",
            None,
        );
        return false;
    }
    if let Some(tree) = tree(root) {
        let mut places = Vec::new();
        trees(tree, name, &mut places, 0);
        if !places.is_empty() {
            return set_trees(b, file, slide, root, (name, n, places), data, charts, path);
        }
    }
    // The relationships of the charts; a chart may stand in two forms.
    let mut rels: BTreeSet<String> = BTreeSet::new();
    // Those other shapes of the slide show.
    let mut others: BTreeSet<String> = BTreeSet::new();
    let (mut there, mut shapes, mut stale) = (false, 0usize, false);
    if let Some(tree) = tree(root) {
        each_shape(tree, false, &mut |shape, older| {
            let chart = shape
                .path(ns::A, &["graphic", "graphicData"])
                .and_then(|g| g.child(ns::C, "chart"))
                .and_then(|c| c.attr_ns(ns::R, "id"))
                .map(str::to_owned);
            if shape_name(shape) != Some(name) {
                others.extend(chart);
                return false;
            }
            there = true;
            if let Some(id) = chart {
                rels.insert(id);
                shapes += usize::from(!older);
                stale |= describe(shape, data.alt.as_deref());
            }
            false
        });
    }
    if !there {
        let known = names(root);
        no_shape(b, path, name, n, &known);
        return false;
    }
    if rels.is_empty() {
        b.error(
            path,
            "the shape is not a chart, or one of a kind Kheru cannot change",
            None,
        );
        return false;
    }
    if data.tree.is_some() {
        b.error(
            &format!("{path}/tree"),
            "the chart is no sunburst and no treemap",
            Some("give its new data as \"categories\" and \"series\""),
        );
        return false;
    }
    let mut changed = data.alt.is_some();
    for rel in rels {
        if b.spent() {
            return false;
        }
        let package = &mut file.package;
        let alone = !others.contains(&rel);
        match put_chart(b, package, slide, (&rel, alone), data, charts, path) {
            Ok(None) => changed = true,
            Ok(Some(new)) => {
                // The shapes of this name show a chart of their own now.
                if let Some(tree) = tree(root) {
                    each_shape(tree, false, &mut |shape, _| {
                        if shape_name(shape) == Some(name)
                            && let Some(chart) = shape
                                .child_mut(ns::A, "graphic")
                                .and_then(|g| g.child_mut(ns::A, "graphicData"))
                                .and_then(|g| g.child_mut(ns::C, "chart"))
                            && let Some(id) = chart
                                .attrs
                                .iter_mut()
                                .find(|a| a.ns.as_deref() == Some(ns::R) && a.value == rel)
                        {
                            id.value.clone_from(&new);
                        }
                        false
                    });
                }
                changed = true;
            }
            Err((at, message, hint)) => {
                b.error(&format!("{path}{at}"), message, hint);
                return false;
            }
        }
    }
    several(b, path, name, n, shapes);
    if stale {
        still_described(b, path, "chart");
    }
    changed
}

/// Gives a place of a slide a chart of its own where others show the same
/// one. A new relationship is returned if `alone` says that the old one is
/// still needed.
fn own_part(
    b: &Builder,
    package: &mut Package,
    slide: &str,
    (rel, alone): (&str, bool),
    kind: &str,
    part: &mut String,
    charts: &mut Charts,
) -> Result<Option<String>, String> {
    let mut new = None;
    if !alone || charts.shared(package, part) {
        // Another place shows the same chart: this one gets its own.
        *part = copy_part(
            package,
            part,
            &mut BTreeMap::new(),
            &mut charts.copied,
            b.limits,
            0,
        )?;
        if alone {
            let target = kheru_ooxml::opc::relative(slide, part);
            for r in package.rels_mut(slide).iter_mut().filter(|r| r.id == rel) {
                r.target.clone_from(&target);
            }
        } else {
            new = Some(package.relate(slide, kind, part));
        }
    }
    Ok(new)
}

/// Takes the workbooks of a chart from the file, except the one it has now.
fn drop_books(package: &mut Package, part: &str, keep: &str, old: Option<&String>) {
    // The old workbook goes with the old data, and so does any other
    // the chart still holds.
    let mut gone: BTreeSet<String> = BTreeSet::new();
    let dead: Vec<(String, bool)> = package
        .rels(part)
        .into_iter()
        .flat_map(|r| r.iter())
        .filter(|r| r.id != keep)
        .filter(|r| old == Some(&r.id) || r.rel_type == ns::rel::PACKAGE)
        .map(|r| (r.id.clone(), r.external))
        .collect();
    for (id, external) in dead {
        if !external {
            gone.extend(package.target(part, &id));
        }
        package.rels_mut(part).remove(&id);
    }
    if !gone.is_empty() {
        for source in package.names() {
            for r in package.rels(source).into_iter().flat_map(|r| r.iter()) {
                if !r.external
                    && let Some(target) = package.target(source, &r.id)
                {
                    gone.remove(&target);
                }
            }
        }
    }
    for part in gone {
        package.remove(&part);
    }
}

/// Changes the chart behind a relationship of a slide. Where others show the
/// same one, it is copied first; a new relationship is returned if `alone`
/// says that the old one is still needed.
fn put_chart(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    (rel, alone): (&str, bool),
    data: &ChartData,
    charts: &mut Charts,
    path: &str,
) -> Result<Option<String>, crate::rework::Wrong> {
    let fail = |message: String| (String::new(), message, None);
    let Some(mut part) = package.target(slide, rel).filter(|t| package.contains(t)) else {
        return Err(fail("the chart is missing in the file".into()));
    };
    let mut root = package
        .xml(&part, &b.limits.package)
        .map_err(|e| fail(format!("the chart cannot be read: {e}")))?;
    let most = crate::rework::Most {
        points: b.limits.max_chart_points,
        series: b.limits.max_chart_series,
        label: b.limits.max_chart_label_chars,
    };
    if let Some(no) = crate::rework::counted(data)
        && let Some(cell) = crate::rework::may_be_counted(&root)
    {
        let books = package.rels(&part).into_iter().flat_map(|r| r.iter());
        let mut books = books
            .filter(|r| r.rel_type == ns::rel::PACKAGE && !r.external)
            .filter_map(|r| package.get(&package.target(&part, &r.id)?));
        if books.any(|p| charts.counts(&p.data, &cell, &b.limits.package)) {
            return Err(no);
        }
    }
    let made = crate::rework::chart(&mut root, data, &most)?;
    b.chart_points = b.chart_points.saturating_add(made.points);
    if b.chart_points > b.limits.max_total_chart_points {
        let most = b.limits.max_total_chart_points;
        return Err(fail(format!(
            "all charts together have more than {most} values"
        )));
    }
    for note in made.notes {
        b.warn(path, note, None);
    }
    let new = own_part(
        b,
        package,
        slide,
        (rel, alone),
        ns::rel::CHART,
        &mut part,
        charts,
    )
    .map_err(fail)?;
    if let Some(book) = &made.book {
        let book = crate::rework::book(book).map_err(fail)?;
        let name = package.free_name("/ppt/embeddings/Microsoft_Excel_Sheet", ".xlsx");
        package
            .put(&name, ns::ct::XLSX, book)
            .map_err(|e| fail(e.to_string()))?;
        let id = package.relate(&part, ns::rel::PACKAGE, &name);
        let old = crate::rework::name_workbook(&mut root, &id);
        drop_books(package, &part, &id, old.as_ref());
    }
    let xml = root.to_document();
    kheru_ooxml::xml::parse(xml.as_bytes(), &b.limits.package)
        .and_then(|_| package.put_xml(&part, ns::ct::CHART, xml))
        .map(|()| new)
        .map_err(|e| fail(format!("the chart cannot be written: {e}")))
}

/// Puts new rows into the tables of this name on a slide.
fn set_table(
    b: &mut Builder,
    root: &mut Element,
    (name, n): (&str, usize),
    data: &TableData,
    lang: Option<&str>,
    budget: &mut Budget,
    path: &str,
) -> bool {
    if !alt_fits(b, data.alt.as_ref(), path) {
        return false;
    }
    let rows = data.rows.as_deref();
    let given = || {
        let name = |key: &'static str, i: usize| format!("{path}/{key}/{i}");
        data.header
            .iter()
            .enumerate()
            .map(move |(i, r)| (name("header", i), r))
            .chain(
                rows.into_iter()
                    .flatten()
                    .enumerate()
                    .map(move |(i, r)| (name("rows", i), r)),
            )
            .chain(
                data.footer
                    .iter()
                    .enumerate()
                    .map(move |(i, r)| (name("footer", i), r)),
            )
    };
    let columns = given().next().map(|(_, r)| r.len());
    if given().count() > b.limits.max_table_rows
        || columns.is_some_and(|c| c > b.limits.max_table_columns)
    {
        let (c, r) = (b.limits.max_table_columns, b.limits.max_table_rows);
        b.error(
            path,
            format!("a table has up to {c} columns and {r} rows"),
            None,
        );
        return false;
    }
    for (at, row) in given() {
        if row.is_empty() || Some(row.len()) != columns {
            b.error(
                &at,
                format!(
                    "the row has {} cells, the first one given has {}",
                    row.len(),
                    columns.unwrap_or(0)
                ),
                Some("give one text for each column, null to leave a cell as it is"),
            );
            return false;
        }
    }
    let paths: Vec<(String, &Vec<Option<Lines>>)> = given().collect();
    for (at, row) in &paths {
        for (i, lines) in row.iter().enumerate() {
            if let Some(lines) = lines
                && !lines_fit(b, lines, &format!("{at}/{i}"))
            {
                return false;
            }
        }
    }
    let wanted = crate::rework::Wanted {
        header: data.header.len(),
        rows: rows.map(<[_]>::len),
        footer: data.footer.len(),
        columns,
        most_rows: b.limits.max_table_rows,
    };
    let bound = Bound::of(root);
    let (mut there, mut shapes, mut stale) = (false, 0usize, false);
    let mut problem: Option<crate::rework::Wrong> = None;
    let mut bottom = 0.0_f64;
    if let Some(tree) = tree(root) {
        each_shape(tree, false, &mut |shape, older| {
            if shape_name(shape) != Some(name) {
                return false;
            }
            there = true;
            let Some(table) = shape
                .child_mut(ns::A, "graphic")
                .and_then(|g| g.child_mut(ns::A, "graphicData"))
                .and_then(|g| g.child_mut(ns::A, "tbl"))
            else {
                return false;
            };
            let outcome = fill_table(table, &wanted, &paths, lang, bound, budget);
            match outcome {
                Err(why) => {
                    problem = Some(why);
                    return true;
                }
                Ok(height) => bottom = bottom.max(set_height(shape, height)),
            }
            shapes += usize::from(!older);
            stale |= describe(shape, data.alt.as_deref());
            false
        });
    }
    if let Some((at, message, hint)) = problem {
        let at = if at.starts_with(path) {
            at
        } else {
            format!("{path}{at}")
        };
        b.error(&at, message, hint);
        return false;
    }
    if !there {
        let known = names(root);
        no_shape(b, path, name, n, &known);
        return false;
    }
    if shapes == 0 {
        b.error(path, "the shape is not a table", None);
        return false;
    }
    several(b, path, name, n, shapes);
    if bottom > b.design.size.height + 1.0 {
        b.warn(
            path,
            "the table reaches below the edge of the slide",
            Some("spread the rows over several slides"),
        );
    }
    if stale {
        still_described(b, path, "table");
    }
    true
}

/// Gives a table its rows and texts. Returns its height in EMU.
fn fill_table(
    table: &mut Element,
    wanted: &crate::rework::Wanted,
    given: &[(String, &Vec<Option<Lines>>)],
    lang: Option<&str>,
    bound: Bound,
    budget: &mut Budget,
) -> Result<f64, crate::rework::Wrong> {
    let mut spend = |nodes: usize| {
        let fits = nodes <= budget.nodes;
        if fits {
            budget.nodes -= nodes;
        } else {
            budget.spent = Some("elements of formatting for new text");
        }
        fits
    };
    let (zones, fresh) = crate::rework::table(table, wanted, &mut spend)?;
    let body = fresh.len();
    // Which row of the table each given one is.
    let place = |i: usize| {
        if i < wanted.header {
            i
        } else if i < wanted.header + wanted.rows.unwrap_or(0) {
            zones.head + i - wanted.header
        } else {
            zones.head + body + i - wanted.header - wanted.rows.unwrap_or(0)
        }
    };
    let mut rows: Vec<&mut Element> = table.elements_mut().filter(|e| e.is(ns::A, "tr")).collect();
    for (i, (at, texts)) in given.iter().enumerate() {
        let index = place(i);
        let new = index
            .checked_sub(zones.head)
            .and_then(|i| fresh.get(i))
            .copied()
            .unwrap_or(false);
        let Some(row) = rows.get_mut(index) else {
            continue;
        };
        let cells = row.elements_mut().filter(|e| e.is(ns::A, "tc"));
        let mut seen = 0;
        for (c, (cell, lines)) in cells.zip(*texts).enumerate() {
            seen += 1;
            let empty = Lines::default();
            let lines = match lines {
                Some(lines) => lines,
                None if new || c >= zones.columns => &empty,
                None => continue,
            };
            let at = format!("{at}/{c}");
            if crate::rework::is_covered(cell) {
                if lines.0.iter().any(|l| !l.text.is_empty()) {
                    return Err((
                        at,
                        "the cell lies below a merged one and cannot be seen".into(),
                        Some("write null for it"),
                    ));
                }
                continue;
            }
            set_text(cell, &lines.0, lang, bound, budget)
                .map_err(|why| (at, format!("the cell cannot take text: {why}"), None))?;
        }
        if seen < texts.len() {
            return Err((
                at.clone(),
                format!("the row has {seen} cells in the file"),
                None,
            ));
        }
    }
    Ok(rows
        .iter()
        .filter_map(|r| r.attr("h")?.parse::<f64>().ok())
        .filter(|h| h.is_finite())
        .map(|h| h.clamp(0.0, 1.0e9))
        .sum())
}

/// Sets how high the frame of a table is; returns where it ends, in points.
fn set_height(shape: &mut Element, height: f64) -> f64 {
    let Some(xfrm) = shape.child_mut(ns::P, "xfrm") else {
        return 0.0;
    };
    let top = xfrm
        .child(ns::A, "off")
        .and_then(|o| o.attr("y")?.parse::<f64>().ok())
        .filter(|y| y.is_finite())
        .unwrap_or(0.0);
    if let Some(ext) = xfrm.child_mut(ns::A, "ext") {
        ext.set_attr("cy", (height.round() as i64).to_string());
    }
    (top + height) / 12_700.0
}

/// Does the changes of a document to the file, as far as they happen
/// inside its parts, and lays out the slides that are added. What is left
/// to do when the file is written is in the plan.
pub fn apply(file: &mut Template, doc: &Document, b: &mut Builder) -> (Plan, Vec<SceneSlide>) {
    let count = file.slides.len();
    let changes: &[Change] = &doc.changes;
    if changes.len() > MAX_CHANGES {
        b.error(
            "/changes",
            format!("there are up to {MAX_CHANGES} changes"),
            None,
        );
        return (Plan::default(), Vec::new());
    }

    // A file holds comments of one form: what is added follows those it has.
    let has = |kind: &str| file.package.parts().any(|(_, p)| p.content_type == kind);
    if has(crate::pptx::CT_MODERN_COMMENTS) {
        b.newer_comments = true;
    } else if b.newer_comments && has(crate::pptx::CT_COMMENTS) {
        b.error(
            "/changes",
            "the comments of the file are in the older form, which cannot say that a matter is settled",
            Some("leave \"settled\" out"),
        );
        return (Plan::default(), Vec::new());
    }

    // First what happens to whole slides.
    let mut removed: BTreeSet<usize> = BTreeSet::new();
    let mut moved: BTreeSet<usize> = BTreeSet::new();
    let mut behind: Vec<Vec<Entry>> = (0..=count).map(|_| Vec::new()).collect();
    let mut valid = vec![false; changes.len()];
    // The slide each change is for, and the copies that are made: for which
    // change and of which slide.
    let mut target: Vec<Option<usize>> = vec![None; changes.len()];
    let mut copies: Vec<(usize, usize)> = Vec::new();
    let exists = |b: &mut Builder, n: u32, path: &str, from: u32| -> bool {
        if (from..=count as u32).contains(&n) {
            return true;
        }
        b.error(
            path,
            format!("the file has no slide {n}"),
            Some(&format!("its slides are numbered 1 to {count}")),
        );
        false
    };
    for (k, change) in changes.iter().enumerate() {
        let path = format!("/changes/{k}");
        let edits = !change.replace.is_empty()
            || change.fill
            || change.title.is_some()
            || change.subtitle.is_some()
            || change.body.is_some()
            || !change.texts.is_empty()
            || !change.pictures.is_empty()
            || !change.charts.is_empty()
            || !change.tables.is_empty()
            || !change.diagrams.is_empty()
            || change.notes.is_some()
            || !change.comments.is_empty()
            || change.hidden.is_some()
            || change.transition.is_some()
            || change.still
            || !change.animate.is_empty()
            || change.build.is_some();
        let named = change.replace.len()
            + change.texts.len()
            + change.pictures.len()
            + change.charts.len()
            + change.tables.len()
            + change.diagrams.len()
            + change.animate.len();
        if !change.with.is_empty() && !(change.fill && change.slide.is_some()) {
            b.error(
                &format!("{path}/with"),
                "\"with\" gives values to the placeholders of one slide; the change needs \"slide\" and \"fill\": true",
                None,
            );
            continue;
        }
        if named > MAX_PER_CHANGE {
            b.error(
                &path,
                format!(
                    "one change names up to {MAX_PER_CHANGE} texts, pictures, charts, tables, diagrams and effects"
                ),
                None,
            );
            continue;
        }
        if change.add.is_some() {
            if change.slide.is_some()
                || edits
                || change.copy
                || change.remove
                || change.move_after.is_some()
            {
                b.error(
                    &path,
                    "a change either adds a slide or changes one",
                    Some("use one change for the new slide and another for the slide that exists"),
                );
                continue;
            }
            let after = match change.after {
                Some(n) if !exists(b, n, &format!("{path}/after"), 0) => continue,
                Some(n) => n as usize,
                None => count,
            };
            behind[after].push(Entry::Added(k));
            valid[k] = true;
            continue;
        }
        if change.after.is_some() && !change.copy {
            b.error(
                &format!("{path}/after"),
                "\"after\" says where a new slide goes; there is no \"add\" and no \"copy\"",
                Some("to move a slide that exists, use \"move_after\""),
            );
            continue;
        }
        let Some(n) = change.slide else {
            let only_replace = (!change.replace.is_empty()
                || change.fill
                || change.still
                || change.transition.is_some())
                && change.title.is_none()
                && change.subtitle.is_none()
                && change.body.is_none()
                && change.texts.is_empty()
                && change.pictures.is_empty()
                && change.charts.is_empty()
                && change.tables.is_empty()
                && change.diagrams.is_empty()
                && change.animate.is_empty()
                && change.build.is_none()
                && !change.copy
                && change.notes.is_none()
                && change.comments.is_empty()
                && change.hidden.is_none()
                && !change.remove
                && change.move_after.is_none();
            if only_replace {
                valid[k] = true;
            } else {
                b.error(
                    &path,
                    "the change does not say which slide it is for",
                    Some("give \"slide\"; only \"replace\", \"fill\", \"transition\" and \"still\" can do without and are then done on every slide"),
                );
            }
            continue;
        };
        if !exists(b, n, &format!("{path}/slide"), 1) {
            continue;
        }
        let index = n as usize - 1;
        if change.copy {
            if change.remove || change.move_after.is_some() {
                b.error(
                    &path,
                    "a change with \"copy\" makes a new slide; the slide itself is moved or removed by another change",
                    Some("\"after\" says where the copy stands"),
                );
                continue;
            }
            let after = change.after.unwrap_or(n);
            if !exists(b, after, &format!("{path}/after"), 0) {
                continue;
            }
            // Copies are counted on from the slides of the file.
            let copy = count + copies.len();
            copies.push((k, index));
            target[k] = Some(copy);
            behind[after as usize].push(Entry::Moved(copy));
            valid[k] = true;
            continue;
        }
        target[k] = Some(index);
        if !edits && !change.remove && change.move_after.is_none() {
            b.warn(&path, "the change changes nothing", None);
        }
        if change.remove {
            removed.insert(index);
            if edits {
                b.warn(
                    &path,
                    format!("slide {n} is removed; what else the change says about it is not done"),
                    None,
                );
            }
        }
        if let Some(after) = change.move_after {
            if !exists(b, after, &format!("{path}/move_after"), 0) {
                continue;
            }
            if !moved.insert(index) {
                b.error(
                    &format!("{path}/move_after"),
                    format!("slide {n} is moved twice"),
                    None,
                );
                continue;
            }
            behind[after as usize].push(Entry::Moved(index));
        }
        valid[k] = true;
    }

    // The slides of the finished file in their order.
    enum Final {
        Kept(usize),
        Added(usize),
    }
    let mut order: Vec<Final> = Vec::new();
    for (at, entries) in behind.iter().enumerate() {
        if at > 0 && !removed.contains(&(at - 1)) && !moved.contains(&(at - 1)) {
            order.push(Final::Kept(at - 1));
        }
        for entry in entries {
            match entry {
                Entry::Moved(i) if !removed.contains(i) => order.push(Final::Kept(*i)),
                Entry::Moved(_) => {}
                Entry::Added(k) => order.push(Final::Added(*k)),
            }
        }
    }
    if order.is_empty() {
        b.error(
            "/changes",
            "the changes leave no slide in the presentation",
            None,
        );
        return (Plan::default(), Vec::new());
    }
    if order.len() > b.limits.max_slides {
        b.error(
            "/changes",
            format!(
                "{} slides; {} is the most",
                order.len(),
                b.limits.max_slides
            ),
            None,
        );
        return (Plan::default(), Vec::new());
    }

    // Copies are made of the slides as the file holds them.
    let mut origin: Vec<usize> = (1..=count).collect();
    let mut copied = 0u64;
    for (k, index) in &copies {
        if b.spent() {
            return (Plan::default(), Vec::new());
        }
        match copy_slide(file, *index, &mut copied, b.limits) {
            Ok(part) => file.slides.push(part),
            Err(why) => {
                b.error(
                    &format!("/changes/{k}/copy"),
                    format!("slide {} cannot be copied: {why}", index + 1),
                    None,
                );
                return (Plan::default(), Vec::new());
            }
        }
        origin.push(index + 1);
    }

    // New slides are laid out with the design of the file.
    b.slide_count = order.len();
    let mut scene = Vec::new();
    let mut plan = Plan::default();
    // The footer of an added slide is that of the slides around it, with
    // what is replaced there.
    let mut replaced: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
    let copy_of: BTreeMap<usize, usize> = copies.iter().map(|c| c.0).zip(count..).collect();
    for (k, change) in changes.iter().enumerate() {
        if valid[k] && change.add.is_none() && !change.replace.is_empty() {
            let slide = match copy_of.get(&k) {
                Some(copy) => Some(*copy),
                None => change.slide.map(|n| (n as usize).saturating_sub(1)),
            };
            replaced.entry(slide).or_default().push(k);
        }
    }
    let pairs_of = |i: usize| {
        let mut all: Vec<(&str, &str)> = [None, Some(i)]
            .iter()
            .filter_map(|slide| replaced.get(slide))
            .flatten()
            .flat_map(|k| &changes[*k].replace)
            .filter(|(old, _)| !old.is_empty())
            .map(|(old, new)| (old.as_str(), new.as_str()))
            .collect();
        all.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(b.0)));
        all
    };
    let mut footers: BTreeMap<usize, Option<Foot>> = BTreeMap::new();
    for (at, slot) in order.iter().enumerate() {
        match slot {
            Final::Kept(i) => plan.order.push(Slot::Kept(file.slides[*i].clone())),
            Final::Added(k) => {
                if b.spent() {
                    break;
                }
                let Some(slide) = changes[*k].add.as_deref() else {
                    continue;
                };
                if slide.section.is_some() {
                    b.warn(
                        &format!("/changes/{k}/add/section"),
                        "\"section\" is not used for a slide added to a file: it joins the section of the slide before it",
                        None,
                    );
                }
                b.slide_path = Some(format!("/changes/{k}/add"));
                plan.order.push(Slot::New(scene.len()));
                let around = order[..at].iter().rev().chain(&order[at..]);
                let foot = around
                    .filter_map(|slot| match slot {
                        Final::Kept(i) => Some(*i),
                        Final::Added(_) => None,
                    })
                    .take(FOOTERS_AROUND)
                    .find_map(|i| {
                        footers
                            .entry(i)
                            .or_insert_with(|| {
                                let part = &file.slides[i];
                                let root = file.package.xml(part, &b.limits.package).ok()?;
                                if b.spent() {
                                    return None;
                                }
                                Foot::of(root, &pairs_of(i))
                            })
                            .clone()
                    });
                let mut footer = doc.footer.clone();
                b.taken = crate::layout::Taken::default();
                if let Some(foot) = foot {
                    footer.number = footer.number.or(Some(foot.number));
                    b.taken.text = footer.text.is_none() && foot.text.is_some();
                    footer.text = footer.text.or(foot.text);
                    if footer.date.is_none()
                        && let Some((date, field)) = foot.date
                    {
                        footer.date = Some(date);
                        b.taken.date_field = field;
                    }
                }
                scene.push(b.slide(slide, at, &footer));
                b.taken = crate::layout::Taken::default();
            }
        }
    }

    // Then what happens inside the slides that stay. First what does not
    // need a slide to be read: the texts to replace are checked, and notes
    // are laid out.
    let parts: Vec<String> = file.slides.clone();
    let mut replacing: Vec<Option<Replacing>> = Vec::with_capacity(changes.len());
    for (k, change) in changes.iter().enumerate() {
        if !valid[k] || change.add.is_some() {
            replacing.push(None);
            continue;
        }
        let path = format!("/changes/{k}");
        // Longer texts first, so that "2025/26" is not spoilt by "2025".
        let mut pairs: Vec<(&String, &String)> = change.replace.iter().collect();
        pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(b.0)));
        let most = b.limits.max_text_bytes;
        let mut usable = Replacing {
            pairs: Vec::new(),
            paths: Vec::new(),
            found: Vec::new(),
        };
        for (old, new) in pairs {
            let at = format!("{path}/replace/{}", step(old));
            if old.is_empty() {
                b.error(&at, "the text to replace is empty", None);
            } else if new.len() > most || old.len() > most {
                b.error(&at, format!("a text is longer than {most} bytes"), None);
            } else if new.contains(['\n', '\r']) {
                b.error(
                    &at,
                    "the new text holds a line end; a replaced text stays within its line",
                    Some("set the whole text of the shape with \"texts\"; there a line end starts a new line"),
                );
            } else {
                usable.pairs.push((old, new));
                usable.paths.push(at);
                usable.found.push(0);
            }
        }
        replacing.push(Some(usable));
        let Some(index) = target[k] else { continue };
        if removed.contains(&index) {
            continue;
        }
        if let Some(notes) = &change.notes {
            let text = b
                .notes_text(notes, &format!("{path}/notes"))
                .unwrap_or_else(crate::text::Text::empty);
            plan.notes.retain(|(part, _)| *part != parts[index]);
            plan.notes.push((parts[index].clone(), text));
        }
        if !change.comments.is_empty() {
            let at = format!("{path}/comments");
            {
                // New marks stand below the ones the slide has, and below
                // those an earlier change of this request adds.
                let old = file
                    .package
                    .targets_by_type(&parts[index], kheru_ooxml::ns::rel::COMMENTS)
                    .into_iter()
                    .filter_map(|name| file.package.xml(&name, &b.limits.package).ok())
                    .map(|root| {
                        // Those in the column where marks without a
                        // place of their own stand.
                        root.elements()
                            .filter(|e| {
                                e.is(kheru_ooxml::ns::P, "cm")
                                    && e.child(kheru_ooxml::ns::P, "pos").and_then(|p| p.attr("x"))
                                        == Some("80")
                            })
                            .take(20)
                            .count()
                    })
                    .sum::<usize>();
                let planned = plan
                    .comments
                    .iter()
                    .find(|(part, _)| *part == parts[index])
                    .map_or(0, |(_, list)| {
                        list.iter().filter(|c| c.at.0 == 10.0).take(20).count()
                    });
                let comments = b.comments_of(&change.comments, old + planned, &at);
                if !comments.is_empty() {
                    match plan
                        .comments
                        .iter_mut()
                        .find(|(part, _)| *part == parts[index])
                    {
                        Some((_, list)) => list.extend(comments),
                        None => plan.comments.push((parts[index].clone(), comments)),
                    }
                }
            }
        }
    }

    // Which changes each slide gets, in their order.
    let mut for_slide: Vec<Vec<usize>> = vec![Vec::new(); parts.len()];
    let mut everywhere: Vec<usize> = Vec::new();
    for (k, change) in changes.iter().enumerate() {
        let Some(usable) = &replacing[k] else {
            continue;
        };
        match target[k] {
            Some(index) => {
                let works = !usable.pairs.is_empty()
                    || change.fill
                    || change.title.is_some()
                    || change.subtitle.is_some()
                    || change.body.is_some()
                    || !change.texts.is_empty()
                    || !change.pictures.is_empty()
                    || !change.charts.is_empty()
                    || !change.tables.is_empty()
                    || !change.diagrams.is_empty()
                    || change.hidden.is_some()
                    || change.transition.is_some()
                    || change.still
                    || !change.animate.is_empty()
                    || change.build.is_some();
                if works {
                    for_slide[index].push(k);
                }
            }
            None if !usable.pairs.is_empty()
                || change.fill
                || change.transition.is_some()
                || change.still =>
            {
                everywhere.push(k);
            }
            None => {}
        }
    }

    // One slide at a time is read, changed and put back, so that a file
    // with many large slides does not have to be held in memory at once.
    let mut budget = Budget::new(b.limits.max_input_bytes);
    let mut stored: BTreeMap<usize, String> = BTreeMap::new();
    let mut stored_clips: BTreeMap<usize, String> = BTreeMap::new();
    let mut finished = true;
    // How many placeholders each change filled.
    let mut filled = vec![0usize; changes.len()];
    let lang = doc.lang.clone();
    for (k, change) in changes.iter().enumerate() {
        if change.fill && replacing[k].is_some() && b.values.is_none() {
            b.error(
                &format!("/changes/{k}/fill"),
                "there is no data to fill in",
                Some("give the values as \"data\" at the top of the document"),
            );
        }
    }
    // How slides appear, checked once for each change.
    let shifts: Vec<Option<Option<crate::motion::Shift>>> = changes
        .iter()
        .enumerate()
        .map(|(k, change)| {
            let t = change.transition.as_ref().filter(|_| valid[k])?;
            let before = b.errors.len();
            let shift = b.transition(t, &format!("/changes/{k}/transition"));
            (b.errors.len() == before).then_some(shift)
        })
        .collect();
    let mut charts = Charts::default();
    for index in 0..parts.len() {
        if removed.contains(&index) {
            continue;
        }
        let mut ks: Vec<usize> = for_slide[index]
            .iter()
            .chain(&everywhere)
            .copied()
            .collect();
        if ks.is_empty() {
            continue;
        }
        ks.sort_unstable();
        if b.spent() || budget.spent.is_some() {
            finished = false;
            break;
        }
        let part = &parts[index];
        let first = format!("/changes/{}", ks[0]);
        let mut root = match file.package.xml(part, &b.limits.package) {
            Ok(root) if root.is(ns::P, "sld") => root,
            other => {
                let why = other
                    .err()
                    .map_or_else(|| "it is not a slide".to_owned(), |e| e.to_string());
                b.error(
                    &first,
                    format!("slide {} of the file cannot be read: {why}", origin[index]),
                    None,
                );
                continue;
            }
        };
        let mut changed = false;
        let mut riders = crate::riders::Riders::of(&mut file.package, part, &mut root);
        let bound = Bound::of(&root);
        // Placeholders are filled first and once, in the slide as the file
        // holds it: what the data or another change puts on the slide is
        // never read as a placeholder.
        let filling: Vec<usize> = ks.iter().copied().filter(|k| changes[*k].fill).collect();
        let asked = Filling::of(changes, &filling);
        let n = origin[index];
        let (new, count) = asked.fill(b, &mut root, n, &mut budget);
        changed |= new;
        for k in &filling {
            filled[*k] += count;
        }
        // The text of diagrams lies in parts of their own, which are read,
        // changed and put back one at a time.
        if ks
            .iter()
            .any(|k| changes[*k].fill || !changes[*k].replace.is_empty())
        {
            for name in diagram_parts(&file.package, part) {
                if b.spent() || budget.spent.is_some() {
                    finished = false;
                    break;
                }
                let mut diagram = match file.package.xml(&name, &b.limits.package) {
                    Ok(root) => root,
                    Err(e) => {
                        b.warn(
                            &first,
                            format!(
                                "a diagram of slide {n} cannot be read and stays as it is: {e}"
                            ),
                            None,
                        );
                        continue;
                    }
                };
                let (mut new, count) = asked.fill(b, &mut diagram, n, &mut budget);
                for k in &filling {
                    filled[*k] += count;
                }
                for k in &ks {
                    if let Some(usable) = replacing[*k].as_mut()
                        && !usable.pairs.is_empty()
                    {
                        let found = &mut usable.found;
                        new |= replace_all(&mut diagram, &usable.pairs, found, &mut budget, 0);
                    }
                }
                if new
                    && let Err(why) = put_diagram(
                        &mut file.package,
                        part,
                        &name,
                        diagram,
                        &mut charts,
                        b.limits,
                    )
                {
                    b.error(
                        &first,
                        format!("a diagram of slide {n} cannot be written: {why}"),
                        None,
                    );
                }
            }
        }
        for k in ks {
            if b.spent() || budget.spent.is_some() {
                finished = false;
                break;
            }
            let change = &changes[k];
            let path = format!("/changes/{k}");
            if let Some(usable) = replacing[k].as_mut()
                && !usable.pairs.is_empty()
            {
                changed |= replace_all(&mut root, &usable.pairs, &mut usable.found, &mut budget, 0);
            }
            let n = origin[index];
            let mut heard = Vec::new();
            if change.still || shifts[k].is_some() {
                sound_rels(&root, &mut heard, 0);
            }
            if change.still {
                changed |= take_out(&mut root, "timing");
            }
            if let Some(shift) = &shifts[k] {
                let clips = crate::motion::heard(shift.as_ref(), &[]);
                let at = format!("{path}/transition/sound");
                let package = &mut file.package;
                let Some(sounds) = store_sounds(b, package, part, clips, &mut stored_clips, &at)
                else {
                    break;
                };
                set_transition(&mut root, shift.as_ref(), &sounds, &b.limits.package);
                changed = true;
            }
            // What is heard no more goes from the file.
            heard.retain(|id| !uses_rel(&root, id, 0));
            if !heard.is_empty() {
                file.package
                    .rels_mut(part)
                    .retain(|r| !heard.contains(&r.id));
            }
            if change.slide.is_none() {
                continue;
            }
            let placeholders: [(&str, &Option<Lines>, &[&str]); 3] = [
                ("title", &change.title, &["title", "ctrTitle"]),
                ("subtitle", &change.subtitle, &["subTitle"]),
                ("body", &change.body, &["body", "", "obj"]),
            ];
            for (key, lines, kinds) in placeholders {
                let Some(lines) = lines else { continue };
                let at = format!("{path}/{key}");
                if !lines_fit(b, lines, &at) {
                    continue;
                }
                match set_placeholder(&mut root, kinds, lines, lang.as_deref(), &mut budget) {
                    Ok(()) => changed = true,
                    Err(why) => {
                        let known = names(&mut root);
                        b.error(
                            &at,
                            format!("slide {n} has no box for a {key} that can be filled: {why}"),
                            Some(&format!(
                                "set the text of a shape by its name with \"texts\"; the shapes of the slide: {}",
                                known.iter().take(12).cloned().collect::<Vec<_>>().join(", ")
                            )),
                        );
                    }
                }
            }
            for (name, lines) in &change.texts {
                let at = format!("{path}/texts/{}", step(name));
                if !lines_fit(b, lines, &at) {
                    continue;
                }
                // Every shape with the name gets the text: the same shape
                // may stand in the file in two forms.
                let (mut done, mut failed, mut shapes) = (0usize, None, 0usize);
                if let Some(tree) = tree(&mut root) {
                    each_shape(tree, false, &mut |shape, older| {
                        if shape_name(shape) == Some(name.as_str()) {
                            match set_text(shape, &lines.0, lang.as_deref(), bound, &mut budget) {
                                Ok(()) => done += 1,
                                Err(why) => failed = Some(why),
                            }
                            shapes += usize::from(!older);
                        }
                        false
                    });
                }
                match (done, failed) {
                    (0, Some(why)) => {
                        b.error(&at, format!("the shape cannot take text: {why}"), None)
                    }
                    (0, None) => {
                        let known = names(&mut root);
                        no_shape(b, &at, name, n, &known);
                    }
                    _ => {
                        changed = true;
                        several(b, &at, name, n, shapes);
                    }
                }
            }
            for (name, picture) in &change.pictures {
                let at = format!("{path}/pictures/{}", step(name));
                if picture.alt.as_ref().is_some_and(|a| a.len() > 4000) {
                    b.error(
                        &format!("{at}/alt"),
                        "a description has up to 4000 bytes",
                        None,
                    );
                    continue;
                }
                let Some(media) = b.load(&picture.src, &at) else {
                    continue;
                };
                let fallback = b.load_fallback(media, picture.fallback.as_deref(), &at);
                let info = b.media[media].info;
                let (mut there, mut pictures) = (false, 0usize);
                if let Some(tree) = tree(&mut root) {
                    each_shape(tree, false, &mut |shape, _| {
                        if shape_name(shape) == Some(name.as_str()) {
                            there = true;
                            let holds = shape
                                .child(ns::P, "blipFill")
                                .is_some_and(|f| f.child(ns::A, "blip").is_some());
                            pictures += usize::from(shape.is(ns::P, "pic") && holds);
                        }
                        false
                    });
                }
                if !there {
                    let known = names(&mut root);
                    no_shape(b, &at, name, n, &known);
                    continue;
                }
                if pictures == 0 {
                    b.error(
                        &at,
                        "the picture of the shape cannot be changed: it is not a picture",
                        None,
                    );
                    continue;
                }
                // The picture becomes a part of the file once, however many
                // shapes show it, and the slide points to it.
                let package = &mut file.package;
                let mut rels = Vec::new();
                for index in [Some(media), fallback].into_iter().flatten() {
                    let stored_part = match stored.get(&index) {
                        Some(name) => name.clone(),
                        None => {
                            let format = b.media[index].info.format;
                            let name = package
                                .free_name("/ppt/media/image", &format!(".{}", format.extension()));
                            let data = b.media[index].data.clone();
                            if let Err(e) = package.put(&name, format.content_type(), data) {
                                b.error(&at, e.to_string(), None);
                                break;
                            }
                            stored.insert(index, name.clone());
                            name
                        }
                    };
                    rels.push(package.relate(part, ns::rel::IMAGE, &stored_part));
                }
                let new = match &rels[..] {
                    [one] if fallback.is_none() && info.format != Format::Svg => NewBlip {
                        bitmap: Some(one),
                        svg: None,
                    },
                    [svg] if fallback.is_none() => NewBlip {
                        bitmap: None,
                        svg: Some(svg),
                    },
                    [svg, bitmap] => NewBlip {
                        bitmap: Some(bitmap),
                        svg: Some(svg),
                    },
                    _ => continue,
                };
                let aspect = f64::from(info.width) / f64::from(info.height.max(1));
                let mut old: Vec<String> = Vec::new();
                let mut shapes = 0usize;
                if let Some(tree) = tree(&mut root) {
                    each_shape(tree, false, &mut |shape, older| {
                        if shape_name(shape) == Some(name.as_str())
                            && shape.is(ns::P, "pic")
                            && let Ok(mut ids) =
                                set_picture(shape, new, aspect, picture.alt.as_deref(), bound)
                        {
                            old.append(&mut ids);
                            shapes += usize::from(!older);
                        }
                        false
                    });
                }
                changed = true;
                several(b, &at, name, n, shapes);
                if picture.alt.is_none() {
                    b.warn(
                        &at,
                        "the new picture has no description for people who cannot see it",
                        Some("give the picture as an object with \"src\" and \"alt\""),
                    );
                }
                // What only the old picture needed goes with it.
                old.sort();
                old.dedup();
                let unused: BTreeSet<String> = old
                    .into_iter()
                    .filter(|id| !rels.contains(id) && !uses_rel(&root, id, 0))
                    .collect();
                if !unused.is_empty() {
                    package.rels_mut(part).retain(|r| !unused.contains(&r.id));
                }
            }
            for (name, data) in &change.charts {
                let at = format!("{path}/charts/{}", step(name));
                changed |= set_chart(b, file, part, &mut root, (name, n), data, &mut charts, &at);
            }
            for (name, data) in &change.tables {
                let at = format!("{path}/tables/{}", step(name));
                let language = lang.as_deref();
                changed |= set_table(b, &mut root, (name, n), data, language, &mut budget, &at);
            }
            for (name, data) in &change.diagrams {
                let at = format!("{path}/diagrams/{}", step(name));
                if alt_fits(b, data.alt.as_ref(), &at) {
                    let package = &mut file.package;
                    let at = at.as_str();
                    let who = (name.as_str(), n);
                    changed |= if let Some(tree) = &data.tree {
                        let kept = (&mut charts, &mut budget);
                        crate::smart::set_boxes(
                            b, package, part, &mut root, who, data, tree, at, kept,
                        )
                    } else {
                        let kept = (data, &mut budget);
                        crate::redraw::set_diagram(b, package, part, &mut root, who, kept, at)
                    };
                }
            }
            changed |= crate::enliven::enliven(
                b,
                file,
                part,
                &mut root,
                (n, &path),
                change,
                &mut stored_clips,
            );
            if let Some(hidden) = change.hidden {
                if hidden {
                    root.set_attr("show", "0");
                } else {
                    root.remove_attr("show");
                }
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        if let Some(riders) = riders.take() {
            riders.follow(b, &mut file.package, part, &mut root, &first);
        }
        // The slide goes back into the file, if it still is sound XML.
        let xml = root.to_document();
        drop(root);
        let kind = file
            .package
            .get(part)
            .map(|p| p.content_type.clone())
            .unwrap_or_default();
        let written = kheru_ooxml::xml::parse(xml.as_bytes(), &b.limits.package)
            .map(|_| ())
            .and_then(|()| file.package.put_xml(part, &kind, xml));
        if let Err(e) = written {
            b.error(
                &first,
                format!("slide {} cannot be written: {e}", origin[index]),
                None,
            );
        }
    }
    if let Some(what) = budget.spent {
        b.error(
            "/changes",
            format!("the changes need more {what} than one request may use"),
            Some("split the changes into several requests"),
        );
    }
    plan.media = stored.into_iter().collect();
    plan.clips = stored_clips.into_iter().collect();

    // What was looked for and is nowhere is worth a word.
    if finished {
        tell_of_notes(b, file, &parts, &origin, &replacing, &target, &|i| {
            removed.contains(&i) || plan.notes.iter().any(|(part, _)| *part == parts[i])
        });
        tell_of_properties(b, &file.package, &doc.info, &replacing);
        for (k, change) in changes.iter().enumerate() {
            let gone = target[k].is_some_and(|i| removed.contains(&i));
            if change.fill
                && replacing[k].is_some()
                && !gone
                && filled[k] == 0
                && b.values.is_some()
            {
                b.warn(
                    &format!("/changes/{k}/fill"),
                    "no placeholder was found",
                    Some("a placeholder stands in the text of a slide as {{name}}, within one paragraph"),
                );
            }
        }
        for (k, usable) in replacing.iter().enumerate() {
            let Some(usable) = usable else { continue };
            let slide = changes[k].slide;
            if target[k].is_some_and(|i| removed.contains(&i)) {
                continue;
            }
            for (((old, _), at), n) in usable.pairs.iter().zip(&usable.paths).zip(&usable.found) {
                if *n == 0 {
                    let short: String = old.chars().take(60).collect();
                    let whereabouts = match slide {
                        Some(n) => format!("on slide {n}"),
                        None => "on any slide".to_owned(),
                    };
                    b.warn(
                        at,
                        format!("\"{short}\" was not found {whereabouts}"),
                        Some("texts are found within one paragraph, not across a line break, and with the same upper and lower case; formulas are not searched"),
                    );
                }
            }
        }
    }
    (plan, scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(xml: &str) -> Element {
        let all = format!(r#"<a:p xmlns:a="{}">{xml}</a:p>"#, ns::A);
        kheru_ooxml::xml::parse(all.as_bytes(), &kheru_ooxml::Limits::default()).unwrap()
    }

    fn texts(p: &Element) -> Vec<String> {
        p.elements()
            .filter(|e| e.is(ns::A, "r"))
            .map(|r| r.child(ns::A, "t").unwrap().text())
            .collect()
    }

    fn budget() -> Budget {
        Budget {
            bytes: 1 << 20,
            matches: 1000,
            nodes: 10_000,
            scan: u64::MAX,
            spent: None,
        }
    }

    /// Replaces in a paragraph and says how often each text was found.
    fn replace(p: &mut Element, pairs: &[(&str, &str)]) -> Vec<usize> {
        let mut found = vec![0; pairs.len()];
        replace_in_paragraph(p, pairs, &mut found, &mut budget());
        found
    }

    #[test]
    fn only_whole_words_count_in_a_title() {
        let to = |text, old, new| with_words_replaced(text, old, new);
        assert_eq!(to("Report 2025", "e", "i"), None);
        let both = to("FY2025 and 2025", "2025", "2026");
        assert_eq!(both.as_deref(), Some("FY2025 and 2026"));
        assert_eq!(
            to("年報2025年", "年報", "計画").as_deref(),
            Some("計画2025年")
        );
        assert_eq!(to("A (x)", "(x)", "").as_deref(), Some("A "));
    }

    #[test]
    fn text_is_replaced_across_pieces() {
        let mut p = para(
            r#"<a:r><a:rPr b="1"/><a:t>Reve</a:t></a:r><a:r><a:t>nue 20</a:t></a:r><a:r><a:t>25 and 2025</a:t></a:r>"#,
        );
        assert_eq!(replace(&mut p, &[("2025", "2026")]), [2]);
        assert_eq!(texts(&p), ["Reve", "nue 2026", " and 2026"]);
        assert_eq!(replace(&mut p, &[("Revenue", "Sales")]), [1]);
        assert_eq!(texts(&p), ["Sales", " 2026", " and 2026"]);
        // The format of the piece it began in stays.
        assert!(p.to_xml().contains(r#"<a:rPr b="1"/><a:t>Sales</a:t>"#));
        // Nothing found, nothing changed.
        let before = p.clone();
        assert_eq!(replace(&mut p, &[("sales", "x")]), [0]);
        assert_eq!(p, before);
    }

    #[test]
    fn a_new_text_that_holds_the_old_one_does_not_loop() {
        let mut p = para(r#"<a:r><a:t>a a a</a:t></a:r>"#);
        assert_eq!(replace(&mut p, &[("a", "aa")]), [3]);
        assert_eq!(texts(&p), ["aa aa aa"]);
        assert_eq!(replace(&mut p, &[("aa", "")]), [3]);
        assert_eq!(texts(&p), ["  "]);
        // An empty text to look for finds nothing and ends.
        assert_eq!(replace(&mut p, &[("", "x")]), [0]);
    }

    #[test]
    fn nothing_is_found_across_a_line_break() {
        let mut p = para(r#"<a:r><a:t>one</a:t></a:r><a:br/><a:r><a:t>two</a:t></a:r>"#);
        assert_eq!(replace(&mut p, &[("onetwo", "x")]), [0]);
        assert_eq!(replace(&mut p, &[("two", "2")]), [1]);
        assert_eq!(texts(&p), ["one", "2"]);
    }

    #[test]
    fn text_with_letters_of_several_bytes_is_replaced() {
        let mut p = para(r#"<a:r><a:t>Größe: 5 m²</a:t></a:r><a:r><a:t> – ça va</a:t></a:r>"#);
        assert_eq!(replace(&mut p, &[("m² –", "m³ —")]), [1]);
        assert_eq!(texts(&p), ["Größe: 5 m³ —", " ça va"]);
    }

    #[test]
    fn texts_are_replaced_side_by_side_not_one_after_another() {
        // What was put in for one text is not taken for another.
        let mut p = para(r#"<a:r><a:t>A B A</a:t></a:r><a:r><a:t>B 2025/26 2025</a:t></a:r>"#);
        let pairs = [
            ("2025/26", "FY26"),
            ("2025", "2026"),
            ("A", "B"),
            ("B", "C"),
        ];
        assert_eq!(replace(&mut p, &pairs), [1, 1, 2, 2]);
        assert_eq!(texts(&p), ["B C B", "C FY26 2026"]);
    }

    #[test]
    fn a_text_over_three_pieces_and_empty_pieces_is_replaced() {
        let mut p = para(
            r#"<a:r><a:t>x{{na</a:t></a:r><a:r><a:t></a:t></a:r><a:r><a:t>m</a:t></a:r><a:r><a:t>e}}y{{name}}</a:t></a:r>"#,
        );
        assert_eq!(replace(&mut p, &[("{{name}}", "Ada")]), [2]);
        assert_eq!(texts(&p), ["xAda", "", "", "yAda"]);
    }

    #[test]
    fn replacing_stops_at_its_limits() {
        let mut p = para(r#"<a:r><a:t>aaaaaaaaaa</a:t></a:r>"#);
        let before = p.clone();
        let mut few = Budget {
            matches: 3,
            ..budget()
        };
        replace_in_paragraph(&mut p, &[("a", "b")], &mut [0], &mut few);
        assert!(few.spent.is_some());
        assert_eq!(p, before);
        let mut small = Budget {
            bytes: 5,
            ..budget()
        };
        replace_in_paragraph(&mut p, &[("a", "bb")], &mut [0], &mut small);
        assert!(small.spent.is_some());
        assert_eq!(p, before);
    }

    fn shape(xml: &str) -> Element {
        let all = format!(
            r#"<p:sp xmlns:p="{}" xmlns:a="{}"><p:txBody><a:bodyPr/>{xml}</p:txBody></p:sp>"#,
            ns::P,
            ns::A
        );
        kheru_ooxml::xml::parse(all.as_bytes(), &kheru_ooxml::Limits::default()).unwrap()
    }

    fn line(text: &str) -> Line {
        Line {
            text: text.into(),
            level: 0,
        }
    }

    #[test]
    fn new_text_is_sound_whatever_prefix_the_file_uses() {
        // The file calls the drawing namespace "d" and says so on the
        // paragraph alone.
        let all = format!(
            r#"<p:sp xmlns:p="{}"><p:txBody><d:bodyPr xmlns:d="{a}"/><d:p xmlns:d="{a}"><d:r><d:rPr b="1"/><d:t>old</d:t></d:r></d:p></p:txBody></p:sp>"#,
            ns::P,
            a = ns::A
        );
        let limits = kheru_ooxml::Limits::default();
        let mut s = kheru_ooxml::xml::parse(all.as_bytes(), &limits).unwrap();
        // The copied format still says "d:rPr" inside; it was renamed.
        set_text(
            &mut s,
            &[line("one\r\ntwo")],
            None,
            Bound::default(),
            &mut budget(),
        )
        .unwrap();
        let again = kheru_ooxml::xml::parse(s.to_document().as_bytes(), &limits).unwrap();
        let body = again.child(ns::P, "txBody").unwrap();
        let p = body.child(ns::A, "p").unwrap();
        assert_eq!(texts(p), ["one", "two"]);
        assert!(p.child(ns::A, "br").is_some());
        assert!(!s.to_xml().contains('\r'));
    }

    #[test]
    fn a_format_beyond_any_real_one_is_not_copied() {
        let fills = "<a:solidFill/>".repeat(MAX_FORMAT_NODES + 1);
        let mut s = shape(&format!(
            "<a:p><a:r><a:rPr>{fills}</a:rPr><a:t>old</a:t></a:r></a:p>"
        ));
        let before = s.clone();
        assert!(
            set_text(
                &mut s,
                &[line("new")],
                None,
                Bound::default(),
                &mut budget()
            )
            .is_err()
        );
        assert_eq!(s, before);

        // And what new text may copy in all is counted.
        let mut s = shape(r#"<a:p><a:r><a:rPr b="1"/><a:t>old</a:t></a:r></a:p>"#);
        let mut tight = Budget {
            nodes: 5,
            ..budget()
        };
        let many: Vec<Line> = (0..10).map(|_| line("x")).collect();
        assert!(set_text(&mut s, &many, None, Bound::default(), &mut tight).is_err());
        assert!(tight.spent.is_some());
    }
}
