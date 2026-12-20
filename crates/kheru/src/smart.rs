//! Boxes of the diagrams PowerPoint calls SmartArt: added, taken away and
//! put into another order.
//!
//! Such a diagram says what it holds, how it is laid out and what came of
//! that last. Only the first is changed here. PowerPoint then lays the
//! diagram out anew when it opens the file; boxes that stay keep what
//! somebody set on them, because the points that hold it stay. For programs
//! that do not lay out, a plain drawing is put in the place of the old one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::{Element, Node, XmlWriter};

use crate::edit::{Budget, Charts};
use crate::layout::Builder;
use crate::model::{BoxNode, DiagramData};
use crate::scene::Rect;
use crate::text::{FontRef, Fonts};

/// The namespace of what a diagram holds.
const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
/// The namespace of the drawing that was made of it last.
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
/// The type of a part with such a drawing.
const CT_DRAWING: &str = "application/vnd.ms-office.drawingml.diagramDrawing+xml";
/// The most boxes of one diagram.
pub(crate) const MAX_BOXES: usize = 500;
/// How deep boxes lie below each other at most.
const MAX_LEVELS: usize = 30;
/// The name of a drawing that only stands in for that of PowerPoint. The
/// viewer knows it.
const STAND_IN: &str = "Kheru stand-in";

/// A box of a diagram in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Point {
    id: String,
    /// The connection that leads to it.
    cxn: String,
    /// The points for the lines to the parent and to the next box.
    trans: Vec<String>,
    text: String,
    assistant: bool,
    children: Vec<Point>,
}

/// The text of a box: a line end between paragraphs and at breaks.
fn text_of(point: &Element) -> String {
    let mut out = Vec::new();
    for p in point
        .child(DGM, "t")
        .into_iter()
        .flat_map(|t| t.children_named(ns::A, "p"))
    {
        let mut line = String::new();
        for part in p.elements() {
            match part.local() {
                "r" | "fld" => {
                    if let Some(t) = part.child(ns::A, "t") {
                        line.push_str(&t.text());
                    }
                }
                "br" => line.push('\n'),
                _ => {}
            }
        }
        out.push(line);
    }
    tidy(&out.join("\n"))
}

/// Texts are compared without what cannot be seen.
fn tidy(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{B}'], "\n")
        .trim()
        .to_owned()
}

/// Whether a connection leads from a box to one below it.
fn is_parent_of(cxn: &Element) -> bool {
    cxn.is(DGM, "cxn") && matches!(cxn.attr("type"), None | Some("parOf"))
}

/// Reads the boxes of a diagram, and the number of the point they hang on.
fn read(data: &Element) -> Result<(String, Vec<Point>), &'static str> {
    const ODD: &str = "the diagram does not hold its boxes as PowerPoint writes them";
    let points = data.child(DGM, "ptLst").ok_or(ODD)?;
    let mut by_id: HashMap<&str, &Element> = HashMap::new();
    let mut root = None;
    for p in points.children_named(DGM, "pt") {
        let id = p.attr("modelId").ok_or(ODD)?;
        if by_id.insert(id, p).is_some() {
            return Err(ODD);
        }
        if p.attr("type") == Some("doc") && root.replace(id).is_some() {
            return Err(ODD);
        }
    }
    let root = root.ok_or(ODD)?;
    let mut below: HashMap<&str, Vec<(u32, &Element)>> = HashMap::new();
    for c in data
        .child(DGM, "cxnLst")
        .into_iter()
        .flat_map(Element::elements)
        .filter(|c| is_parent_of(c))
    {
        let order = c
            .attr("srcOrd")
            .and_then(|o| o.parse().ok())
            .unwrap_or(u32::MAX);
        below
            .entry(c.attr("srcId").ok_or(ODD)?)
            .or_default()
            .push((order, c));
    }
    for list in below.values_mut() {
        list.sort_by_key(|(order, _)| *order);
    }
    struct Walk<'a> {
        by_id: HashMap<&'a str, &'a Element>,
        below: HashMap<&'a str, Vec<(u32, &'a Element)>>,
        seen: HashSet<&'a str>,
    }
    fn under<'a>(w: &mut Walk<'a>, id: &str, depth: usize) -> Result<Vec<Point>, &'static str> {
        let list = w.below.remove(id).unwrap_or_default();
        let mut out = Vec::with_capacity(list.len().min(MAX_BOXES));
        for (_, c) in list {
            let id = c.attr("destId").ok_or(ODD)?;
            let Some(&point) = w.by_id.get(id) else {
                continue;
            };
            if !matches!(point.attr("type"), None | Some("node" | "asst")) {
                continue;
            }
            if depth >= MAX_LEVELS || w.seen.len() >= MAX_BOXES || !w.seen.insert(id) {
                return Err("the diagram holds more boxes than can be changed, or in a ring");
            }
            out.push(Point {
                id: id.to_owned(),
                cxn: c.attr("modelId").ok_or(ODD)?.to_owned(),
                trans: ["parTransId", "sibTransId"]
                    .iter()
                    .filter_map(|k| c.attr(k))
                    .map(str::to_owned)
                    .collect(),
                text: text_of(point),
                assistant: point.attr("type") == Some("asst"),
                children: under(w, id, depth + 1)?,
            });
        }
        Ok(out)
    }
    let mut walk = Walk {
        by_id,
        below,
        seen: HashSet::new(),
    };
    let boxes = under(&mut walk, root, 0)?;
    Ok((root.to_owned(), boxes))
}

/// The boxes of a diagram as they are written in JSON.
pub(crate) fn boxes(data: &Element) -> Option<Vec<BoxNode>> {
    fn as_written(points: &[Point]) -> Vec<BoxNode> {
        points
            .iter()
            .map(|p| BoxNode {
                name: p.text.clone(),
                assistant: p.assistant.then_some(true),
                children: as_written(&p.children),
            })
            .collect()
    }
    read(data).ok().map(|(_, b)| as_written(&b))
}

/// The part with what a diagram holds, if a shape shows one.
pub(crate) fn data_part(package: &Package, slide: &str, shape: &Element) -> Option<String> {
    part_of(package, slide, shape, "dm")
}

fn part_of(package: &Package, slide: &str, shape: &Element, which: &str) -> Option<String> {
    let id = shape
        .is(ns::P, "graphicFrame")
        .then(|| shape.path(ns::A, &["graphic", "graphicData"]))??
        .child(DGM, "relIds")?
        .attr_ns(ns::R, which)?;
    let part = package.target(slide, id)?;
    let of = match which {
        "dm" => "diagramData+xml",
        "lo" => "diagramLayout+xml",
        _ => return None,
    };
    // A file may call anything a diagram.
    package
        .get(&part)?
        .content_type
        .to_ascii_lowercase()
        .ends_with(&of.to_ascii_lowercase())
        .then_some(part)
}

/// A box as it is to be: a new one, or one that stays.
struct Wanted<'a> {
    node: &'a BoxNode,
    /// The number of the old box in the order they were read.
    old: Option<usize>,
    /// Its place among `Plan::all`, or none if it lies at the top.
    parent: Option<usize>,
    depth: usize,
    /// Which one it is below its parent.
    order: usize,
}

/// An old box without those below it.
struct Known<'a> {
    point: &'a Point,
    parent: Option<usize>,
    depth: usize,
    used: bool,
}

fn known<'a>(points: &'a [Point], parent: Option<usize>, depth: usize, out: &mut Vec<Known<'a>>) {
    for p in points {
        let at = out.len();
        out.push(Known {
            point: p,
            parent,
            depth,
            used: false,
        });
        known(&p.children, Some(at), depth + 1, out);
    }
}

/// Finds the old box for every one that is wanted. Those below the same
/// parent come first, then the same text anywhere.
fn matched<'a>(tree: &'a [BoxNode], old: &mut [Known]) -> Vec<Wanted<'a>> {
    fn flat<'a>(
        tree: &'a [BoxNode],
        parent: Option<usize>,
        depth: usize,
        out: &mut Vec<Wanted<'a>>,
    ) {
        for (order, node) in tree.iter().enumerate() {
            let at = out.len();
            out.push(Wanted {
                node,
                old: None,
                parent,
                depth,
                order,
            });
            flat(&node.children, Some(at), depth + 1, out);
        }
    }
    let mut all = Vec::new();
    flat(tree, None, 0, &mut all);
    let mut by_text: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, k) in old.iter().enumerate() {
        by_text.entry(k.point.text.clone()).or_default().push(i);
    }
    let texts: Vec<String> = all.iter().map(|w| tidy(&w.node.name)).collect();
    for near in [true, false] {
        for i in 0..all.len() {
            if all[i].old.is_some() {
                continue;
            }
            let parent = all[i].parent.map(|p| all[p].old);
            let found = by_text.get(&texts[i]).and_then(|list| {
                list.iter().copied().find(|&k| {
                    let here = match parent {
                        None => old[k].parent.is_none(),
                        Some(p) => p.is_some() && old[k].parent == p,
                    };
                    !old[k].used && (here || !near)
                })
            });
            if let Some(k) = found {
                old[k].used = true;
                all[i].old = Some(k);
            }
        }
    }
    all
}

/// Numbers for new points, the same for the same change.
struct Ids {
    taken: HashSet<String>,
    next: u64,
}

impl Ids {
    fn new(data: &Element) -> Self {
        let mut taken = HashSet::new();
        data.walk(&mut |e| taken.extend(e.attr("modelId").map(str::to_ascii_uppercase)));
        Self { taken, next: 1 }
    }

    fn take(&mut self) -> String {
        loop {
            let id = format!("{{4B484552-5500-4000-8000-{:012X}}}", self.next);
            self.next += 1;
            if self.taken.insert(id.clone()) {
                return id;
            }
        }
    }
}

/// Takes off what belonged to the old text alone.
fn without_links(e: &mut Element, depth: usize) {
    e.children.retain(|n| {
        !matches!(n, Node::Element(c)
            if matches!(c.local(), "hlinkClick" | "hlinkMouseOver" | "hlinkHover"))
    });
    if depth < 300 {
        e.elements_mut().for_each(|c| without_links(c, depth + 1));
    }
}

/// A message and how to help.
type Wrong = (String, Option<&'static str>);

fn plain(message: impl Into<String>) -> Wrong {
    (message.into(), None)
}

/// What came of a change.
struct Done {
    /// The numbers of all points that are gone.
    gone: HashSet<String>,
    /// How many boxes are new.
    new: usize,
}

/// Writes the wanted boxes into what the diagram holds.
fn rewrite(
    data: &mut Element,
    tree: &[BoxNode],
    lang: Option<&str>,
    budget: &mut Budget,
) -> Result<Done, Wrong> {
    let (root, points) = read(data).map_err(plain)?;
    let mut old = Vec::new();
    known(&points, None, 0, &mut old);
    let all = matched(tree, &mut old);
    let mut ids = Ids::new(data);
    let prefix = data
        .child(DGM, "ptLst")
        .and_then(|l| l.name.rsplit_once(':'))
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let el = |local: &str| Element::new(&format!("{prefix}{local}"), DGM);

    let mut gone: HashSet<String> = old
        .iter()
        .filter(|k| !k.used)
        .flat_map(|k| k.point.trans.iter().chain([&k.point.id, &k.point.cxn]))
        .cloned()
        .collect();
    // Two connections may name one point for their lines.
    for k in old.iter().filter(|k| k.used) {
        gone.remove(&k.point.id);
        for t in &k.point.trans {
            gone.remove(t);
        }
    }
    let list = data
        .child(DGM, "ptLst")
        .ok_or_else(|| plain("the diagram holds no boxes"))?;
    let source: HashMap<&str, &Element> = list
        .children_named(DGM, "pt")
        .filter_map(|p| Some((p.attr("modelId")?, p)))
        .collect();
    // Text for new boxes looks like that of a box on the same level.
    let mut like: BTreeMap<usize, &Element> = BTreeMap::new();
    for k in &old {
        if let Some(p) = source.get(k.point.id.as_str()) {
            like.entry(k.depth).or_insert(p);
        }
    }
    let nearest = |depth: usize| {
        like.range(..=depth)
            .next_back()
            .or_else(|| like.iter().next())
            .map(|(_, p)| *p)
    };
    let mut new_points: Vec<Element> = Vec::new();
    let mut cxns: Vec<Element> = Vec::new();
    let mut names: Vec<String> = Vec::with_capacity(all.len());
    let mut kinds: HashMap<String, bool> = HashMap::new();
    let mut new = 0;
    let old_cxns: HashMap<&str, &Element> = data
        .child(DGM, "cxnLst")
        .into_iter()
        .flat_map(Element::elements)
        .filter(|c| is_parent_of(c))
        .filter_map(|c| Some((c.attr("modelId")?, c)))
        .collect();
    for w in &all {
        let above = w.parent.map_or(root.as_str(), |p| names[p].as_str());
        let mut cxn;
        let id;
        if let Some(k) = w.old {
            let point = old[k].point;
            id = point.id.clone();
            if let Some(a) = w.node.assistant.filter(|a| *a != point.assistant) {
                kinds.insert(id.clone(), a);
            }
            cxn = old_cxns
                .get(point.cxn.as_str())
                .map(|c| (*c).clone())
                .ok_or_else(|| plain("the diagram has lost a connection"))?;
        } else {
            new += 1;
            id = ids.take();
            let number = ids.take();
            let mut point = el("pt");
            point.set_attr("modelId", id.clone());
            if w.node.assistant == Some(true) {
                point.set_attr("type", "asst");
            }
            let pattern = nearest(w.depth);
            let mut props = el("prSet");
            if let Some(v) = pattern
                .and_then(|p| p.child(DGM, "prSet"))
                .and_then(|p| p.attr("custT"))
            {
                // The size of its text was set by hand.
                props.set_attr("custT", v.to_owned());
            }
            let mut body = pattern
                .and_then(|p| p.child(DGM, "t"))
                .filter(|t| crate::edit::size(t) <= 2000)
                .cloned()
                .unwrap_or_else(|| {
                    let mut t = el("t");
                    t.children = vec![
                        Node::Element(Element::new("a:bodyPr", ns::A)),
                        Node::Element(Element::new("a:lstStyle", ns::A)),
                    ];
                    t
                });
            without_links(&mut body, 0);
            let text = tidy(&w.node.name);
            let body = crate::edit::with_text(body, &text, lang, data, budget).map_err(plain)?;
            point.children = vec![
                Node::Element(props),
                Node::Element(el("spPr")),
                Node::Element(body),
            ];
            new_points.push(point);
            cxn = el("cxn");
            cxn.set_attr("modelId", number.clone());
            for (kind, key) in [("parTrans", "parTransId"), ("sibTrans", "sibTransId")] {
                let line = ids.take();
                let mut point = el("pt");
                point.set_attr("modelId", line.clone());
                point.set_attr("type", kind);
                point.set_attr("cxnId", number.clone());
                point.children = vec![Node::Element(el("prSet")), Node::Element(el("spPr"))];
                new_points.push(point);
                cxn.set_attr(key, line);
            }
            cxn.set_attr("destOrd", "0");
        }
        cxn.set_attr("srcId", above.to_owned());
        cxn.set_attr("destId", id.clone());
        cxn.set_attr("srcOrd", w.order.to_string());
        cxns.push(cxn);
        names.push(id);
    }
    let moved: HashSet<String> = old.iter().map(|k| k.point.cxn.clone()).collect();

    // What was drawn of a box that is gone goes with it.
    let drawn: Vec<String> = list
        .children_named(DGM, "pt")
        .filter(|p| {
            p.attr("type") == Some("pres")
                && p.child(DGM, "prSet")
                    .and_then(|s| s.attr("presAssocID"))
                    .is_some_and(|a| gone.contains(a))
        })
        .filter_map(|p| p.attr("modelId").map(str::to_owned))
        .collect();
    gone.extend(drawn);
    if let Some(list) = data.child_mut(DGM, "ptLst") {
        list.children.retain(
            |n| !matches!(n, Node::Element(p) if p.attr("modelId").is_some_and(|i| gone.contains(i))),
        );
        for p in list.elements_mut() {
            match p.attr("modelId").and_then(|i| kinds.get(i)) {
                Some(true) => p.set_attr("type", "asst"),
                Some(false) => p.remove_attr("type"),
                None => {}
            }
        }
        list.children
            .extend(new_points.into_iter().map(Node::Element));
    }
    if data.child(DGM, "cxnLst").is_none() {
        let at = data
            .children
            .iter()
            .position(|n| matches!(n, Node::Element(e) if e.is(DGM, "ptLst")))
            .map_or(0, |i| i + 1);
        data.children.insert(at, Node::Element(el("cxnLst")));
    }
    if let Some(list) = data.child_mut(DGM, "cxnLst") {
        list.children.retain(|n| {
            let Node::Element(c) = n else { return true };
            // PowerPoint works the order of what it draws out anew. The old
            // one contradicts the boxes: it then shows the old order, or
            // nothing. Which shape is which box's is all it needs.
            let stale = match c.attr("type") {
                Some("presParOf") => true,
                Some("presOf") => c.attr("destOrd").is_some_and(|o| o != "0"),
                _ => false,
            };
            if stale {
                return false;
            }
            let is = |k: &str, set: &HashSet<String>| c.attr(k).is_some_and(|i| set.contains(i));
            !is("modelId", &moved) && !is("srcId", &gone) && !is("destId", &gone)
        });
        let mut together: Vec<Node> = cxns.into_iter().map(Node::Element).collect();
        together.append(&mut list.children);
        list.children = together;
    }
    Ok(Done { gone, new })
}

/// Where the diagram stands and what belongs to it.
struct Found {
    data: String,
    layout: Option<String>,
    frame: Rect,
    described: bool,
}

/// Counts the boxes and looks at how deep they lie.
fn fits(tree: &[BoxNode], depth: usize, count: &mut usize) -> Result<(), String> {
    if depth >= MAX_LEVELS && !tree.is_empty() {
        return Err(format!(
            "boxes lie at most {MAX_LEVELS} deep below each other"
        ));
    }
    *count += tree.len();
    if *count > MAX_BOXES {
        return Err(format!("a diagram takes up to {MAX_BOXES} boxes"));
    }
    tree.iter()
        .try_for_each(|n| fits(&n.children, depth + 1, count))
}

/// Gives the diagrams of a name the boxes the change lists. Says whether
/// the slide has changed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_boxes(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    root: &mut Element,
    (name, n): (&str, usize),
    data: &DiagramData,
    tree: &[BoxNode],
    path: &str,
    (charts, budget): (&mut Charts, &mut Budget),
) -> bool {
    let at = format!("{path}/tree");
    if data.source.is_some() || !data.replace.is_empty() {
        b.error(
            path,
            "\"tree\" lists the boxes of a SmartArt graphic, which has no source",
            Some("give either \"tree\", or \"source\" and \"replace\""),
        );
        return false;
    }
    let mut count = 0;
    if let Err(why) = fits(tree, 0, &mut count) {
        b.error(&at, why, None);
        return false;
    }
    if count == 0 {
        b.error(
            &at,
            "a diagram needs at least one box",
            Some("to take the whole shape away, do it in PowerPoint"),
        );
        return false;
    }
    let mut long = false;
    let most = b.limits.max_text_bytes;
    each(tree, &mut |x| long |= x.name.len() > most);
    if long {
        b.error(&at, format!("a text is longer than {most} bytes"), None);
        return false;
    }
    let mut places = Vec::new();
    let mut other = 0usize;
    if let Some(tree) = crate::edit::tree(root) {
        crate::redraw::find(tree, 0, &mut |shape| {
            if crate::edit::shape_name(shape) != Some(name) {
                return;
            }
            let frame = crate::redraw::frame_of(shape);
            match (data_part(package, slide, shape), frame) {
                (Some(part), Some((frame, alt))) => places.push(Found {
                    data: part,
                    layout: part_of(package, slide, shape, "lo"),
                    frame,
                    described: alt,
                }),
                _ => other += 1,
            }
        });
    }
    if places.is_empty() {
        if other > 0 {
            b.error(
                &at,
                "the shape is no SmartArt graphic, so it has no boxes to list",
                Some("a diagram Kheru drew takes \"source\" or \"replace\""),
            );
        } else {
            let known = crate::edit::names(root);
            crate::edit::no_shape(b, path, name, n, &known);
        }
        return false;
    }
    let many = places.len();
    let mut changed = false;
    let mut seen = BTreeSet::new();
    for place in places {
        if b.spent() || !seen.insert(place.data.clone()) {
            continue;
        }
        match boxed(b, package, slide, root, &place, tree, &at, (charts, budget)) {
            Ok(()) => changed = true,
            Err((message, hint)) => {
                b.error(&at, message, hint);
                return changed;
            }
        }
        if data.alt.is_none() && place.described {
            b.warn(
                path,
                "the old description of the diagram stays",
                Some("give a new one as \"alt\""),
            );
        }
    }
    if let (Some(alt), Some(tree)) = (&data.alt, crate::edit::tree(root)) {
        crate::redraw::describe(tree, name, alt, 0);
    }
    crate::edit::several(b, path, name, n, many);
    changed
}

fn each<'a>(tree: &'a [BoxNode], f: &mut impl FnMut(&'a BoxNode)) {
    for n in tree {
        f(n);
        each(&n.children, f);
    }
}

#[allow(clippy::too_many_arguments)]
fn boxed(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    root: &Element,
    place: &Found,
    tree: &[BoxNode],
    path: &str,
    (charts, budget): (&mut Charts, &mut Budget),
) -> Result<(), Wrong> {
    let limits = b.limits;
    let mut data = package
        .xml(&place.data, &limits.package)
        .map_err(|e| plain(format!("the diagram cannot be read: {e}")))?;
    let before = data.clone();
    let done = rewrite(&mut data, tree, b.lang.as_deref(), budget)?;

    let (mut held, mut steps) = (false, false);
    root.walk(&mut |e| {
        if e.is(ns::A, "dgm")
            && let Some(id) = e.attr("id")
        {
            steps = true;
            held |= done.gone.contains(id);
        }
    });
    if held {
        return Err((
            "effects of the slide move a box that is taken away".into(),
            Some("take the effects off with \"still\" in a change before"),
        ));
    }
    if steps && done.new > 0 {
        b.warn(
            path,
            "the diagram appears box by box; new boxes have no effect and are there from the start",
            Some("set the effect of the diagram anew in PowerPoint"),
        );
    }
    let mut pictures = false;
    before.walk(&mut |e| pictures |= e.is(ns::A, "blip"));
    if pictures && done.new > 0 {
        b.warn(
            path,
            "the boxes of the diagram hold pictures; new ones have an empty place for theirs",
            Some("put them in in PowerPoint"),
        );
    }
    if let Some(most) = place
        .layout
        .as_ref()
        .and_then(|l| package.xml(l, &limits.package).ok())
        .and_then(|l| most_boxes(&l))
        && tree.len() > most
    {
        b.warn(
            path,
            format!(
                "this kind of diagram shows {most} boxes at the top level; the others are not seen"
            ),
            None,
        );
    }

    // The drawing for programs that do not lay it out.
    let mut named = None;
    data.walk(&mut |e| {
        if e.is(DSP, "dataModelExt") {
            named = e.attr("relId").map(str::to_owned);
        }
    });
    let old = named
        .as_ref()
        .and_then(|id| package.target(slide, id))
        .filter(|p| {
            package
                .get(p)
                .is_some_and(|p| p.content_type.eq_ignore_ascii_case(CT_DRAWING))
        });
    let last = old
        .as_ref()
        .and_then(|p| package.xml(p, &limits.package).ok());
    let fonts = &b.design.fonts();
    let mut drawing = draw(&data, last.as_ref(), place.frame, fonts)
        .filter(|d| d.len() <= 8 << 20)
        .and_then(|d| kheru_ooxml::xml::parse(d.as_bytes(), &limits.package).ok());
    if drawing.is_none() {
        // Without the look of the old one.
        drawing = draw(&data, None, place.frame, fonts)
            .and_then(|d| kheru_ooxml::xml::parse(d.as_bytes(), &limits.package).ok());
    }
    let drawing = drawing.ok_or_else(|| plain("the diagram cannot be drawn"))?;
    if let (Some(part), Some(id)) = (&old, &named) {
        let mut rels = Vec::new();
        crate::edit::rels_of(&drawing, &mut rels, 0);
        crate::edit::put_diagram(package, slide, part, drawing, charts, limits).map_err(plain)?;
        if let Some(part) = package.target(slide, id)
            && package.rels(&part).is_some()
        {
            package.rels_mut(&part).retain(|r| rels.contains(&r.id));
        }
    } else {
        let part = package.free_name("/ppt/diagrams/drawing", ".xml");
        package
            .put_xml(&part, CT_DRAWING, drawing.to_document())
            .map_err(|e| plain(e.to_string()))?;
        let id = package.relate(slide, crate::edit::DIAGRAM_DRAWING, &part);
        name_drawing(&mut data, &id);
    }
    crate::edit::put_diagram(package, slide, &place.data, data, charts, limits).map_err(plain)
}

/// Says in the diagram which drawing is its own.
fn name_drawing(data: &mut Element, id: &str) {
    let prefix = data
        .name
        .rsplit_once(':')
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let mut entry = Element::new("dsp:dataModelExt", DSP);
    entry.set_attr("xmlns:dsp", DSP);
    entry.set_attr("relId", id);
    entry.set_attr("minVer", DGM);
    let mut ext = Element::new("a:ext", ns::A);
    ext.set_attr("xmlns:a", ns::A);
    ext.set_attr("uri", DSP);
    ext.children.push(Node::Element(entry));
    if data.child(DGM, "extLst").is_none() {
        let list = Element::new(&format!("{prefix}extLst"), DGM);
        data.children.push(Node::Element(list));
    }
    if let Some(list) = data.child_mut(DGM, "extLst") {
        list.children.retain(
            |n| !matches!(n, Node::Element(e) if e.elements().any(|x| x.is(DSP, "dataModelExt"))),
        );
        list.children.push(Node::Element(ext));
    }
}

/// How many boxes a layout shows at the top level, if it says so.
fn most_boxes(layout: &Element) -> Option<usize> {
    layout
        .path(DGM, &["layoutNode", "varLst", "chMax"])?
        .attr("val")?
        .parse()
        .ok()
        .filter(|n| *n > 0)
}

/// How a box looked last.
struct Look {
    /// Its shape, fill and line, without its place.
    props: String,
    style: String,
    /// The colour of its text.
    ink: String,
}

/// What each box looked like in the drawing, by the number of the box.
fn looks(data: &Element, drawing: &Element) -> HashMap<String, Look> {
    const SHAPES: [&str; 14] = [
        "rect",
        "roundRect",
        "round1Rect",
        "round2SameRect",
        "round2DiagRect",
        "snip1Rect",
        "snip2SameRect",
        "snip2DiagRect",
        "snipRoundRect",
        "ellipse",
        "flowChartAlternateProcess",
        "octagon",
        "plaque",
        "bevel",
    ];
    let owner: HashMap<&str, &str> = data
        .child(DGM, "ptLst")
        .into_iter()
        .flat_map(Element::elements)
        .filter_map(|p| {
            Some((
                p.attr("modelId")?,
                p.child(DGM, "prSet")?.attr("presAssocID")?,
            ))
        })
        .collect();
    let mut out = HashMap::new();
    let Some(tree) = drawing.elements().find(|e| e.local() == "spTree") else {
        return out;
    };
    for shape in tree.children_named(DSP, "sp") {
        let Some(of) = shape.attr("modelId").and_then(|i| owner.get(i)) else {
            continue;
        };
        let Some(body) = shape.child(DSP, "txBody") else {
            continue;
        };
        let Some(mut props) = shape.child(DSP, "spPr").cloned() else {
            continue;
        };
        if out.contains_key(*of) || crate::edit::size(&props) > 200 {
            continue;
        }
        let known = props
            .child(ns::A, "prstGeom")
            .and_then(|g| g.attr("prst"))
            .is_some_and(|g| SHAPES.contains(&g));
        props.children.retain(|n| {
            !matches!(n, Node::Element(e)
                if matches!(e.local(), "xfrm" | "custGeom") || (e.local() == "prstGeom" && !known))
        });
        let mut inner = String::new();
        if !known {
            inner.push_str("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
        }
        for e in props.elements() {
            inner.push_str(&e.to_xml());
        }
        let mut ink = None;
        body.walk(&mut |e| {
            if ink.is_none() && e.is(ns::A, "rPr") {
                ink = Some(e.child(ns::A, "solidFill").map(Element::to_xml));
            }
        });
        let style = shape
            .child(DSP, "style")
            .filter(|s| crate::edit::size(s) <= 60)
            .map(Element::to_xml)
            .unwrap_or_default();
        out.insert(
            (*of).to_owned(),
            Look {
                props: inner,
                style,
                ink: ink.flatten().unwrap_or_default(),
            },
        );
    }
    out
}

/// The room text has inside a box, as a share of it.
const ROOM: f64 = 0.88;

/// Whether lines of text fit into a box. Each has its size as a share.
fn holds(lines: &[(String, usize)], size: f64, w: f64, h: f64, font: &str) -> bool {
    let mut high = 0.0;
    for (text, level) in lines {
        let size = size * if *level > 0 { SMALLER } else { 1.0 };
        let room = w - f64::from(u32::try_from(*level).unwrap_or(0)) * size;
        for line in text.split('\n') {
            let (mut x, mut rows) = (0.0, 1.0);
            for word in line.split(' ') {
                let long: f64 = word
                    .chars()
                    .map(|c| crate::text::char_width(font, false, c) * size)
                    .sum();
                if long > room {
                    return false;
                }
                let gap = if x > 0.0 { size * 0.28 } else { 0.0 };
                if x + gap + long > room {
                    rows += 1.0;
                    x = long;
                } else {
                    x += gap + long;
                }
            }
            high += rows * size * 1.2;
            if high > h {
                return false;
            }
        }
    }
    true
}

/// How much smaller the text below the first level is.
const SMALLER: f64 = 0.8;

/// A box of the drawing that stands in.
struct Drawn {
    of: String,
    at: Rect,
    lines: Vec<(String, usize)>,
}

fn listed(point: &Point, level: usize, out: &mut Vec<(String, usize)>) {
    out.push((point.text.clone(), level));
    for c in &point.children {
        listed(c, level + 1, out);
    }
}

/// Lays boxes out as a tree from the top down.
fn as_tree(points: &[Point], w: f64, h: f64) -> (Vec<Drawn>, Vec<[f64; 4]>) {
    fn leaves(p: &Point) -> usize {
        p.children.iter().map(leaves).sum::<usize>().max(1)
    }
    fn levels(points: &[Point]) -> usize {
        points
            .iter()
            .map(|p| 1 + levels(&p.children))
            .max()
            .unwrap_or(0)
    }
    struct Size {
        step: f64,
        w: f64,
        h: f64,
        down: f64,
        top: f64,
    }
    fn place(
        points: &[Point],
        mut x: f64,
        depth: usize,
        s: &Size,
        out: &mut (Vec<Drawn>, Vec<[f64; 4]>),
    ) -> Vec<f64> {
        let mut middles = Vec::new();
        for p in points {
            let wide = leaves(p) as f64 * s.step;
            let below = place(&p.children, x, depth + 1, s, out);
            let middle = match (below.first(), below.last()) {
                (Some(a), Some(b)) => f64::midpoint(*a, *b),
                _ => x + wide / 2.0,
            };
            let y = s.top + depth as f64 * s.down;
            for m in below {
                out.1.push([middle, y + s.h, m, y + s.down]);
            }
            out.0.push(Drawn {
                of: p.id.clone(),
                at: Rect::new(middle - s.w / 2.0, y, s.w, s.h),
                lines: vec![(p.text.clone(), 0)],
            });
            middles.push(middle);
            x += wide;
        }
        middles
    }
    let columns: usize = points.iter().map(leaves).sum();
    let rows = levels(points) as f64;
    let step = w / columns.max(1) as f64;
    let wide = (step * 0.86).min(w * 0.3);
    let high = (h / (rows * 1.5 - 0.5)).min(wide * 0.6);
    let step = step.min(wide * 1.3);
    let size = Size {
        step,
        w: wide,
        h: high,
        down: high * 1.5,
        top: (h - high * (rows * 1.5 - 0.5)) / 2.0,
    };
    let mut out = (Vec::new(), Vec::new());
    place(
        points,
        (w - step * columns as f64) / 2.0,
        0,
        &size,
        &mut out,
    );
    out
}

/// Lays boxes out side by side in rows, with what lies below them inside.
fn as_rows(points: &[Point], w: f64, h: f64, one: bool) -> Vec<Drawn> {
    const GAP: f64 = 0.18;
    let n = points.len().max(1);
    let size = |columns: usize| {
        let rows = n.div_ceil(columns) as f64;
        let wide = w / (columns as f64 * (1.0 + GAP) - GAP);
        let gap = wide * GAP;
        let high = ((h - gap * (rows - 1.0)) / rows).min(wide * 0.62);
        (wide.min(high.max(1.0) * 2.4), high.max(1.0), gap)
    };
    let least = if one { n.min(6) } else { 1 };
    let columns = (least..=n.min(12))
        .max_by(|a, b| {
            let area = |c: &usize| size(*c).0 * size(*c).1;
            area(a).total_cmp(&area(b))
        })
        .unwrap_or(1);
    let (wide, high, gap) = size(columns);
    let rows = n.div_ceil(columns) as f64;
    let top = (h - rows * high - (rows - 1.0) * gap) / 2.0;
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let row = i / columns;
            let in_row = (n - row * columns).min(columns) as f64;
            let left = (w - in_row * wide - (in_row - 1.0) * gap) / 2.0;
            let mut lines = Vec::new();
            listed(p, 0, &mut lines);
            Drawn {
                of: p.id.clone(),
                at: Rect::new(
                    left + (i % columns) as f64 * (wide + gap),
                    top + row as f64 * (high + gap),
                    wide,
                    high,
                ),
                lines,
            }
        })
        .collect()
}

fn emu(points: f64) -> i64 {
    (points * 12_700.0).round() as i64
}

/// The drawing that stands in until PowerPoint has made its own.
fn draw(data: &Element, last: Option<&Element>, frame: Rect, fonts: &Fonts) -> Option<String> {
    let (root, points) = read(data).ok()?;
    let props = data
        .child(DGM, "ptLst")?
        .elements()
        .find(|p| p.attr("modelId") == Some(&root))?
        .child(DGM, "prSet");
    let kind = props.and_then(|p| p.attr("loCatId")).unwrap_or_default();
    let (boxes, lines) =
        if kind == "hierarchy" || points.len() == 1 && !points[0].children.is_empty() {
            as_tree(&points, frame.w, frame.h)
        } else {
            (
                as_rows(&points, frame.w, frame.h, kind == "process"),
                Vec::new(),
            )
        };
    let font = fonts.family(&FontRef::Body);
    let fits = |size: f64| {
        boxes
            .iter()
            .all(|b| holds(&b.lines, size, b.at.w * ROOM, b.at.h * ROOM, font))
    };
    let size = (5..=28)
        .rev()
        .map(f64::from)
        .find(|s| fits(*s))
        .unwrap_or(5.0);
    let looks = last.map(|l| looks(data, l)).unwrap_or_default();
    // New boxes look like the first of those whose look is known.
    let usual = boxes.iter().find_map(|b| looks.get(&b.of)).or_else(|| {
        let mut ids: Vec<&String> = looks.keys().collect();
        ids.sort();
        ids.first().and_then(|i| looks.get(*i))
    });

    let mut w = XmlWriter::document();
    w.start("dsp:drawing");
    let mut have = BTreeSet::from(["xmlns:dsp", "xmlns:a", "xmlns:r"]);
    w.attr("xmlns:dsp", DSP)
        .attr("xmlns:a", ns::A)
        .attr("xmlns:r", ns::R);
    for a in last.into_iter().flat_map(|l| &l.attrs) {
        if a.name.starts_with("xmlns:") && have.insert(&a.name) {
            w.attr(&a.name, &a.value);
        }
    }
    w.start("dsp:spTree");
    w.raw(&format!(
        "<dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"{STAND_IN}\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>"
    ));
    let nv = "<dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/></dsp:nvSpPr>";
    let mut number = 0u64;
    let mut id = || {
        number += 1;
        format!("{{4B484552-5500-4000-9000-{number:012X}}}")
    };
    for [x0, y0, x1, y1] in lines {
        let (left, wide) = (x0.min(x1), emu((x1 - x0).abs()));
        let high = emu(y1 - y0);
        let (from, to) = (emu(x0 - left), emu(x1 - left));
        let half = high / 2;
        w.start("dsp:sp").attr("modelId", id());
        w.raw(nv);
        w.raw(&format!(
            "<dsp:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{wide}\" cy=\"{high}\"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"{wide}\" h=\"{high}\" fill=\"none\"><a:moveTo><a:pt x=\"{from}\" y=\"0\"/></a:moveTo><a:lnTo><a:pt x=\"{from}\" y=\"{half}\"/></a:lnTo><a:lnTo><a:pt x=\"{to}\" y=\"{half}\"/></a:lnTo><a:lnTo><a:pt x=\"{to}\" y=\"{high}\"/></a:lnTo></a:path></a:pathLst></a:custGeom><a:noFill/><a:ln w=\"12700\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"50000\"/><a:lumOff val=\"50000\"/></a:schemeClr></a:solidFill></a:ln></dsp:spPr>",
            emu(left),
            emu(y0)
        ));
        w.end();
    }
    let arrows = kind == "process";
    for (i, b) in boxes.iter().enumerate() {
        let at = |r: Rect| {
            format!(
                "<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>",
                emu(r.x),
                emu(r.y),
                emu(r.w),
                emu(r.h)
            )
        };
        let look = looks.get(&b.of).or(usual);
        w.start("dsp:sp").attr("modelId", id());
        w.raw(nv);
        w.raw(&format!(
            "<dsp:spPr><a:xfrm>{}</a:xfrm>{}</dsp:spPr>",
            at(b.at),
            look.map_or(
                "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill>",
                |l| &l.props
            )
        ));
        match look {
            Some(l) => w.raw(&l.style),
            None => w.raw("<dsp:style><a:lnRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:lnRef><a:fillRef idx=\"1\"><a:schemeClr val=\"accent1\"/></a:fillRef><a:effectRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:effectRef><a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/></a:fontRef></dsp:style>"),
        };
        let (align, anchor) = if b.lines.len() > 1 {
            ("l", "t")
        } else {
            ("ctr", "ctr")
        };
        let (side, up) = (
            emu(b.at.w * (1.0 - ROOM) / 2.0),
            emu(b.at.h * (1.0 - ROOM) / 2.0),
        );
        w.raw(&format!("<dsp:txBody><a:bodyPr wrap=\"square\" lIns=\"{side}\" tIns=\"{up}\" rIns=\"{side}\" bIns=\"{up}\" anchor=\"{anchor}\"><a:noAutofit/></a:bodyPr><a:lstStyle/>"));
        for (text, level) in &b.lines {
            let s = if *level > 0 { size * SMALLER } else { size };
            for line in text.split('\n') {
                w.start("a:p");
                if *level > 0 {
                    let indent = emu(s);
                    w.raw(&format!(
                        "<a:pPr marL=\"{}\" indent=\"-{indent}\" algn=\"{align}\"><a:buChar char=\"•\"/></a:pPr>",
                        indent * i64::try_from(*level).unwrap_or(1)
                    ));
                } else {
                    w.raw(&format!("<a:pPr algn=\"{align}\"><a:buNone/></a:pPr>"));
                }
                w.start("a:r");
                w.raw(&format!(
                    "<a:rPr sz=\"{:.0}\">{}</a:rPr>",
                    s * 100.0,
                    look.map_or("", |l| &l.ink)
                ));
                w.start("a:t").text(line).end();
                w.end();
                w.end();
            }
        }
        w.raw("</dsp:txBody>");
        w.raw(&format!("<dsp:txXfrm>{}</dsp:txXfrm>", at(b.at)));
        w.end();
        if arrows
            && let Some(next) = boxes.get(i + 1)
            && next.at.x > b.at.x
        {
            let gap = next.at.x - b.at.right();
            let r = Rect::new(
                b.at.right() + gap * 0.15,
                b.at.y + b.at.h / 2.0 - gap * 0.4,
                gap * 0.7,
                gap * 0.8,
            );
            w.start("dsp:sp").attr("modelId", id());
            w.raw(nv);
            w.raw(&format!("<dsp:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"50000\"/><a:lumOff val=\"50000\"/></a:schemeClr></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr>", at(r)));
            w.end();
        }
    }
    w.end();
    w.end();
    Some(w.finish())
}
