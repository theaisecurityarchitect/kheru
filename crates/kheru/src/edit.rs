//! Changes to a presentation that exists: texts, pictures and notes of its
//! slides, slides taken out, moved and added. Whatever a change does not
//! name stays as it is in the file.
//!
//! The file is not trusted: one slide is worked on at a time, and what the
//! changes may add to it is counted.

use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::image::Format;
use kheru_ooxml::ns;
use kheru_ooxml::xml::{Attr, Element, Node};

use crate::layout::Builder;
use crate::model::{Change, Document, Line, Lines};
use crate::pptx::{Plan, Slot};
use crate::scene::SceneSlide;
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
struct Budget {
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

/// How many elements an element is, with all below it.
fn size(e: &Element) -> usize {
    1 + e.elements().map(size).sum::<usize>()
}

/// The name of a shape and of what it is: its own element name.
fn shape_name(shape: &Element) -> Option<&str> {
    shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .elements()
        .find(|e| e.local() == "cNvPr")?
        .attr("name")
}

/// What a shape is a placeholder for: its type, "" for a content box.
fn placeholder(shape: &Element) -> Option<&str> {
    let ph = shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .elements()
        .find(|e| e.local() == "nvPr")?
        .child(ns::P, "ph")?;
    Some(ph.attr("type").unwrap_or(""))
}

fn is_shape(e: &Element) -> bool {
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

fn tree(root: &mut Element) -> Option<&mut Element> {
    root.child_mut(ns::P, "cSld")?.child_mut(ns::P, "spTree")
}

/// The names of the shapes of a slide, for hints: some of them, cut short.
fn names(root: &mut Element) -> Vec<String> {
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
fn matches(all: &str, pairs: &[(&str, &str)], budget: &mut Budget) -> Vec<(usize, usize, usize)> {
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
            Node::Element(e) if e.is(ns::A, "r") && e.child(ns::A, "t").is_some() => {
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
            .find(|e| e.is(ns::A, "r") || e.is(ns::A, "fld"))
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

/// Whether anything below an element still uses a relationship.
fn uses_rel(e: &Element, rel: &str, depth: usize) -> bool {
    e.attrs
        .iter()
        .any(|a| a.ns.as_deref() == Some(ns::R) && a.value == rel)
        || (depth < 300 && e.elements().any(|c| uses_rel(c, rel, depth + 1)))
}

/// The relationships an element and everything below it use.
fn rels_of(e: &Element, out: &mut Vec<String>, depth: usize) {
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
fn no_shape(b: &mut Builder, path: &str, name: &str, slide: usize, known: &[String]) {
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
fn several(b: &mut Builder, path: &str, name: &str, slide: usize, count: usize) {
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
fn step(name: &str) -> String {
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

    // First what happens to whole slides.
    let mut removed: BTreeSet<usize> = BTreeSet::new();
    let mut moved: BTreeSet<usize> = BTreeSet::new();
    let mut behind: Vec<Vec<Entry>> = (0..=count).map(|_| Vec::new()).collect();
    let mut valid = vec![false; changes.len()];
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
            || change.notes.is_some()
            || !change.comments.is_empty()
            || change.hidden.is_some();
        if change.replace.len() + change.texts.len() + change.pictures.len() > MAX_PER_CHANGE {
            b.error(
                &path,
                format!("one change names up to {MAX_PER_CHANGE} texts and pictures"),
                None,
            );
            continue;
        }
        if change.add.is_some() {
            if change.slide.is_some() || edits || change.remove || change.move_after.is_some() {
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
        if change.after.is_some() {
            b.error(
                &format!("{path}/after"),
                "\"after\" says where a new slide goes; there is no \"add\"",
                Some("to move a slide that exists, use \"move_after\""),
            );
            continue;
        }
        let Some(n) = change.slide else {
            let only_replace = (!change.replace.is_empty() || change.fill)
                && change.title.is_none()
                && change.subtitle.is_none()
                && change.body.is_none()
                && change.texts.is_empty()
                && change.pictures.is_empty()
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
                    Some("give \"slide\"; only \"replace\" and \"fill\" can do without and are then done on every slide"),
                );
            }
            continue;
        };
        if !exists(b, n, &format!("{path}/slide"), 1) {
            continue;
        }
        let index = n as usize - 1;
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

    // New slides are laid out with the design of the file.
    b.slide_count = order.len();
    let mut scene = Vec::new();
    let mut plan = Plan::default();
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
                scene.push(b.slide(slide, at, &doc.footer));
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
        let Some(n) = change.slide else { continue };
        let index = n as usize - 1;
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
            // The comments PowerPoint writes since 2021 are built in
            // another way, and a file holds one kind: whether PowerPoint
            // keeps both side by side is not known.
            let modern = !file
                .package
                .targets_by_type(&parts[index], crate::pptx::REL_MODERN_COMMENTS)
                .is_empty()
                || file
                    .package
                    .parts()
                    .any(|(_, p)| p.content_type == crate::pptx::CT_MODERN_COMMENTS);
            if modern {
                b.error(
                    &at,
                    "the file has comments of the kind PowerPoint writes since 2021, and Kheru cannot add to those yet",
                    Some("add the comment in PowerPoint"),
                );
            } else {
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
    let mut for_slide: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut everywhere: Vec<usize> = Vec::new();
    for (k, change) in changes.iter().enumerate() {
        let Some(usable) = &replacing[k] else {
            continue;
        };
        match change.slide {
            Some(n) => {
                let works = !usable.pairs.is_empty()
                    || change.fill
                    || change.title.is_some()
                    || change.subtitle.is_some()
                    || change.body.is_some()
                    || !change.texts.is_empty()
                    || !change.pictures.is_empty()
                    || change.hidden.is_some();
                if works {
                    for_slide[n as usize - 1].push(k);
                }
            }
            None if !usable.pairs.is_empty() || change.fill => everywhere.push(k),
            None => {}
        }
    }

    // One slide at a time is read, changed and put back, so that a file
    // with many large slides does not have to be held in memory at once.
    let mut budget = Budget {
        bytes: b.limits.max_input_bytes,
        matches: MAX_REPLACEMENTS,
        nodes: MAX_ADDED_NODES,
        scan: MAX_SCANNED,
        spent: None,
    };
    let mut stored: BTreeMap<usize, String> = BTreeMap::new();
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
    for index in 0..count {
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
                    format!("slide {} of the file cannot be read: {why}", index + 1),
                    None,
                );
                continue;
            }
        };
        let mut changed = false;
        let bound = Bound::of(&root);
        // Placeholders are filled first and once, in the slide as the file
        // holds it: what the data or another change puts on the slide is
        // never read as a placeholder.
        let filling: Vec<usize> = ks.iter().copied().filter(|k| changes[*k].fill).collect();
        if let Some(&k) = filling.first()
            && let Some(values) = b.values.take()
        {
            let n = index + 1;
            let at = format!("/changes/{k}/fill");
            let mut found = BTreeSet::new();
            if placeholders(&root, &mut found, 0) {
                let found: Vec<String> = found.into_iter().collect();
                let mut work = b.fill_work;
                let outcome =
                    crate::fill::texts(&values, lang.as_deref(), &found, &b.limits.data, &mut work);
                b.fill_work = work;
                match outcome {
                    Ok(texts) => {
                        // A value with a line end stays within its line.
                        let values: BTreeMap<String, String> = found
                            .into_iter()
                            .zip(texts.into_iter().map(|t| t.replace(['\n', '\r'], " ")))
                            .collect();
                        let mut count = 0;
                        changed |= fill_all(&mut root, &values, &mut count, &mut budget, 0);
                        for k in &filling {
                            filled[*k] += count;
                        }
                    }
                    Err(problems) => {
                        for p in problems.into_iter().take(20) {
                            // The place is the number of the placeholder.
                            let which = p
                                .path
                                .rsplit('/')
                                .next()
                                .and_then(|i| i.parse::<usize>().ok())
                                .and_then(|i| found.get(i));
                            let message = match which {
                                Some(w) => {
                                    let short: String = w.chars().take(80).collect();
                                    format!("slide {n}, {short}: {}", p.message)
                                }
                                None => format!("slide {n}: {}", p.message),
                            };
                            b.error(&at, message, p.hint.as_deref());
                        }
                    }
                }
            } else {
                b.error(
                    &at,
                    format!(
                        "slide {n} holds more than {MAX_PLACEHOLDERS} placeholders, or one longer than {MAX_PLACEHOLDER_BYTES} bytes"
                    ),
                    Some("write \\{{ for two braces that are meant as text"),
                );
            }
            b.values = Some(values);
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
            let n = index + 1;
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
                format!("slide {} cannot be written: {e}", index + 1),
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

    // What was looked for and is nowhere is worth a word.
    if finished {
        for (k, change) in changes.iter().enumerate() {
            let gone = change
                .slide
                .and_then(|n| (n as usize).checked_sub(1))
                .is_some_and(|i| removed.contains(&i));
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
            if slide
                .and_then(|n| (n as usize).checked_sub(1))
                .is_some_and(|i| removed.contains(&i))
            {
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
