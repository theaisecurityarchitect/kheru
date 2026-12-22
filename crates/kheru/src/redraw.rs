//! Diagrams of a file that are drawn anew from their source.
//!
//! The source stays with the group of shapes as a tag: that is how add-ins
//! keep what they know about a shape, and PowerPoint carries it along when
//! it saves the file or copies the shape. It is read back as carefully as
//! anything else in a file.

use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::{Element, Node, XmlWriter};
use serde_json::{Value, json};

use crate::diagram::DiagramSource;
use crate::edit::Budget;
use crate::layout::Builder;
use crate::model::{BoxNode, DiagramData, DiagramEl};
use crate::scene::{Rect, Shape, ShapeKind};
use crate::{Failure, Limits, Problem};

/// The type of a part that holds tags.
const CT_TAGS: &str = "application/vnd.openxmlformats-officedocument.presentationml.tags+xml";
/// The name of the tag. PowerPoint writes names of tags in capitals.
const TAG: &str = "KHERU_DIAGRAM";
/// How deep groups are looked through.
const DEPTH: usize = 300;

/// What is kept of a diagram besides its shapes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Origin {
    /// The notation it was drawn from.
    pub source: String,
    /// The room it was given, as shares of the frame of its shapes: left,
    /// top, width and height.
    pub room: [f64; 4],
    /// Whether it stands on an area with text in the colour of the
    /// background.
    pub turned: bool,
}

impl Origin {
    pub(crate) fn new(source: &str, room: Rect, frame: Rect, turned: bool) -> Self {
        let (w, h) = (frame.w.max(1.0), frame.h.max(1.0));
        Self {
            source: source.to_owned(),
            room: [
                (room.x - frame.x) / w,
                (room.y - frame.y) / h,
                room.w / w,
                room.h / h,
            ],
            turned,
        }
    }

    /// The room, where the shapes have come to lie since.
    fn room_at(&self, frame: Rect) -> Rect {
        let [x, y, w, h] = self.room;
        Rect::new(
            frame.x + x * frame.w,
            frame.y + y * frame.h,
            w * frame.w,
            h * frame.h,
        )
    }

    /// Adds the part with the tag and says the relationship to it.
    pub(crate) fn add_to(
        &self,
        pkg: &mut Package,
        slide: &str,
    ) -> Result<String, kheru_ooxml::Error> {
        // As JSON, so that line ends come through as they are.
        let value = json!({"source": self.source, "room": self.room, "turned": self.turned});
        let mut w = XmlWriter::document();
        w.start("p:tagLst")
            .attr("xmlns:a", ns::A)
            .attr("xmlns:r", ns::R)
            .attr("xmlns:p", ns::P);
        w.start("p:tag")
            .attr("name", TAG)
            .attr("val", value.to_string())
            .end();
        w.end();
        let name = pkg.free_name("/ppt/tags/tag", ".xml");
        pkg.put_xml(&name, CT_TAGS, w.finish())?;
        Ok(pkg.relate(slide, ns::rel::TAGS, &name))
    }

    /// Reads what a part with tags holds. Nothing that does not look as
    /// Kheru writes it.
    pub(crate) fn read(pkg: &Package, part: &str, limits: &Limits) -> Option<Self> {
        let root = pkg.xml(part, &limits.package).ok()?;
        let tag = root
            .elements()
            .find(|t| t.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(TAG)))?;
        let value: Value = serde_json::from_str(tag.attr("val")?).ok()?;
        let source = value.get("source")?.as_str()?;
        if source.len() > limits.max_input_bytes {
            return None;
        }
        let numbers = value.get("room")?.as_array()?;
        let mut room = [0.0; 4];
        if numbers.len() != 4 {
            return None;
        }
        for (to, v) in room.iter_mut().zip(numbers) {
            *to = v.as_f64().filter(|v| v.abs() <= 1000.0)?;
        }
        (room[2] > 0.0 && room[3] > 0.0).then(|| Self {
            source: source.to_owned(),
            room,
            turned: value.get("turned").and_then(Value::as_bool) == Some(true),
        })
    }
}

/// Where a diagram stands in a slide.
struct Place {
    id: String,
    frame: Rect,
    rotate: f64,
    alt: Option<String>,
    /// The relationship to its tags.
    tags: Option<String>,
    /// Whether it is a group, so that it can be a diagram of Kheru.
    group: bool,
}

pub(crate) fn props(shape: &Element) -> Option<&Element> {
    shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .child(ns::P, "cNvPr")
}

pub(crate) fn tags_of(shape: &Element) -> Option<&str> {
    shape
        .elements()
        .find(|e| e.local().starts_with("nv"))?
        .path(ns::P, &["nvPr", "custDataLst", "tags"])?
        .attr_ns(ns::R, "id")
}

/// Where a shape says it stands.
fn place_of(shape: &Element) -> Option<Place> {
    let props = props(shape)?;
    let at = shape
        .child(ns::P, "grpSpPr")
        .or_else(|| shape.child(ns::P, "spPr"))
        .and_then(|p| p.child(ns::A, "xfrm"))
        .or_else(|| shape.child(ns::P, "xfrm"))?;
    let number = |tag: &str, key: &str| -> Option<f64> {
        let v: i32 = at.child(ns::A, tag)?.attr(key)?.parse().ok()?;
        Some(f64::from(v) / 12_700.0)
    };
    let (w, h) = (number("ext", "cx")?, number("ext", "cy")?);
    Some(Place {
        id: props.attr("id")?.to_owned(),
        frame: Rect::new(
            number("off", "x")?,
            number("off", "y")?,
            w.max(1.0),
            h.max(1.0),
        ),
        rotate: at
            .attr("rot")
            .and_then(|r| r.parse::<i32>().ok())
            .map_or(0.0, |r| f64::from(r) / 60_000.0),
        alt: props.attr("descr").map(str::to_owned),
        tags: tags_of(shape).map(str::to_owned),
        group: shape.is(ns::P, "grpSp"),
    })
}

/// Where a shape stands, and whether it is described in words.
pub(crate) fn frame_of(shape: &Element) -> Option<(Rect, bool)> {
    place_of(shape).map(|p| (p.frame, p.alt.is_some_and(|a| !a.trim().is_empty())))
}

/// Describes every shape of a name anew.
pub(crate) fn describe(parent: &mut Element, name: &str, alt: &str, depth: usize) {
    for child in parent.elements_mut() {
        if props(child).and_then(|p| p.attr("name")) == Some(name)
            && let Some(p) = child
                .elements_mut()
                .find(|e| e.local().starts_with("nv"))
                .and_then(|e| e.child_mut(ns::P, "cNvPr"))
        {
            p.set_attr("descr", alt);
        }
        let holds = child.is(ns::P, "grpSp")
            || child.is(ns::MC, "AlternateContent")
            || child.is(ns::MC, "Choice");
        if holds && depth < DEPTH {
            describe(child, name, alt, depth + 1);
        }
    }
}

/// Looks at every shape, groups before what they hold, until `f` is true.
pub(crate) fn find(parent: &Element, depth: usize, f: &mut dyn FnMut(&Element)) {
    for child in parent.elements() {
        if crate::edit::is_shape(child) || child.is(ns::P, "grpSp") {
            f(child);
        }
        let holds = child.is(ns::P, "grpSp")
            || child.is(ns::MC, "AlternateContent")
            || child.is(ns::MC, "Choice");
        if holds && depth < DEPTH {
            find(child, depth + 1, f);
        }
    }
}

/// Puts another shape in the place of one, given by its number.
fn exchange(parent: &mut Element, id: &str, new: &Element, depth: usize) -> Option<Element> {
    for node in &mut parent.children {
        let Node::Element(child) = node else {
            continue;
        };
        if props(child).and_then(|p| p.attr("id")) == Some(id) {
            let old = std::mem::replace(node, Node::Element(new.clone()));
            return match old {
                Node::Element(old) => Some(old),
                _ => None,
            };
        }
        if depth < DEPTH
            && let Some(old) = exchange(child, id, new, depth + 1)
        {
            return Some(old);
        }
    }
    None
}

/// The numbers of all shapes in an element.
fn ids(e: &Element) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    e.walk(&mut |e| {
        if e.is(ns::P, "cNvPr") {
            out.extend(e.attr("id").map(str::to_owned));
        }
    });
    out
}

/// Takes lines off shapes that are gone.
pub(crate) fn let_go(e: &mut Element, gone: &BTreeSet<String>, depth: usize) {
    e.children.retain(|n| {
        !matches!(n, Node::Element(c) if matches!(c.local(), "stCxn" | "endCxn")
            && c.attr("id").is_some_and(|id| gone.contains(id)))
    });
    if depth < DEPTH {
        e.elements_mut().for_each(|c| let_go(c, gone, depth + 1));
    }
}

/// Takes away what is said about building up a shape.
pub(crate) fn unbuild(e: &mut Element, id: &str, depth: usize) {
    if e.is(ns::P, "timing") {
        if let Some(list) = e.child_mut(ns::P, "bldLst") {
            list.children
                .retain(|n| !matches!(n, Node::Element(c) if c.attr("spid") == Some(id)));
            if list.elements().next().is_none() {
                e.children
                    .retain(|n| !matches!(n, Node::Element(c) if c.is(ns::P, "bldLst")));
            }
        }
    } else if depth < 3 {
        e.elements_mut().for_each(|c| unbuild(c, id, depth + 1));
    }
}

/// The texts of shapes, in the order of the alphabet.
fn words_of(shapes: &[Shape]) -> Vec<String> {
    let mut flat = Vec::new();
    crate::scene::flat(shapes, &mut flat);
    let mut out: Vec<String> = flat
        .into_iter()
        .filter_map(|s| match &s.kind {
            ShapeKind::Text(t) => Some(squeezed(&t.text.plain())),
            _ => None,
        })
        .filter(|t| !t.is_empty())
        .collect();
    out.sort_unstable();
    out
}

fn squeezed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The same of what a file holds.
fn words_in(group: &Element) -> Vec<String> {
    let mut out = Vec::new();
    group.walk(&mut |e| {
        if e.is(ns::P, "txBody") {
            let mut text = String::new();
            e.walk(&mut |t| {
                if t.is(ns::A, "t") {
                    text.push_str(&t.text());
                }
            });
            out.push(squeezed(&text));
        }
    });
    out.retain(|t| !t.is_empty());
    out.sort_unstable();
    out
}

/// The most bytes the source of a diagram may have.
pub(crate) const MAX_SOURCE: usize = 1 << 20;

/// Texts of a source that are exchanged, side by side: the longest first
/// where two start at the same place.
struct Exchange<'a> {
    /// What is looked for, what comes there, and which of the request it is.
    pairs: Vec<(&'a str, &'a str)>,
    numbers: Vec<usize>,
    /// How many bytes the source may still grow by.
    room: usize,
    budget: &'a mut Budget,
}

/// The source would be longer than one may be, or the work is up.
struct TooLong;

impl<'a> Exchange<'a> {
    fn new(replace: &'a BTreeMap<String, String>, len: usize, budget: &'a mut Budget) -> Self {
        let mut all: Vec<(usize, (&str, &str))> = replace
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .enumerate()
            .collect();
        all.sort_by_key(|(_, (old, _))| std::cmp::Reverse(old.len()));
        let (numbers, pairs) = all.into_iter().unzip();
        Self {
            pairs,
            numbers,
            room: MAX_SOURCE.saturating_sub(len),
            budget,
        }
    }

    /// Counts how often each text was found.
    fn text(&mut self, text: &str, found: &mut [usize]) -> Result<String, TooLong> {
        let places = crate::edit::matches(text, &self.pairs, self.budget);
        if self.budget.is_spent() {
            return Err(TooLong);
        }
        // Looked at before anything is put together.
        let mut len = text.len();
        for (start, end, i) in &places {
            len = len - (end - start) + self.pairs[*i].1.len();
            if len > text.len() + self.room {
                return Err(TooLong);
            }
        }
        self.room = text.len() + self.room - len;
        let mut out = String::with_capacity(len);
        let mut at = 0;
        for (start, end, i) in places {
            found[self.numbers[i]] += 1;
            out.push_str(&text[at..start]);
            out.push_str(self.pairs[i].1);
            at = end;
        }
        out.push_str(&text[at..]);
        Ok(out)
    }

    /// The same in the texts of a source that is written as JSON.
    fn value(&mut self, value: &mut Value, found: &mut [usize]) -> Result<(), TooLong> {
        match value {
            Value::String(s) => *s = self.text(s, found)?,
            Value::Array(a) => {
                for v in a {
                    self.value(v, found)?;
                }
            }
            Value::Object(o) => {
                for v in o.values_mut() {
                    self.value(v, found)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The source with the texts exchanged.
fn rewritten(
    source: &str,
    replace: &BTreeMap<String, String>,
    found: &mut [usize],
    budget: &mut Budget,
) -> Result<String, TooLong> {
    if source.len() > MAX_SOURCE {
        return Err(TooLong);
    }
    if replace.is_empty() {
        return Ok(source.to_owned());
    }
    let mut exchange = Exchange::new(replace, source.len(), budget);
    if source.trim_start().starts_with('{')
        && let Ok(mut value) = serde_json::from_str::<Value>(source)
    {
        exchange.value(&mut value, found)?;
        return Ok(value.to_string());
    }
    exchange.text(source, found)
}

/// Draws the diagrams of a name anew. Says whether the slide has changed.
pub(crate) fn set_diagram(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    root: &mut Element,
    (name, n): (&str, usize),
    (data, budget): (&DiagramData, &mut Budget),
    path: &str,
) -> bool {
    if data.source.is_none() && data.replace.is_empty() && data.alt.is_none() {
        b.warn(
            path,
            "nothing is said about the diagram",
            Some("give \"source\", \"replace\" or \"alt\""),
        );
        return false;
    }
    let mut places = Vec::new();
    let mut without_place = false;
    if let Some(tree) = crate::edit::tree(root) {
        find(tree, 0, &mut |shape| {
            if props(shape).and_then(|p| p.attr("name")) == Some(name) {
                match place_of(shape) {
                    Some(p) => places.push(p),
                    None => without_place = true,
                }
            }
        });
    }
    if places.is_empty() {
        if without_place {
            b.error(
                path,
                "the shape takes its place from the layout, so there is none for a diagram",
                Some("name a group or a picture, or add a new slide with the diagram"),
            );
        } else {
            let known = crate::edit::names(root);
            crate::edit::no_shape(b, path, name, n, &known);
        }
        return false;
    }
    let count = places.len();
    let mut found = vec![0; data.replace.len()];
    let mut changed = false;
    for place in &places {
        if b.spent() {
            return changed;
        }
        let kept = (&mut found[..], &mut *budget);
        match redrawn(b, package, slide, root, place, name, data, kept, path) {
            Ok(()) => changed = true,
            Err(message) => {
                // What is wrong with the notation is told already.
                if !message.0.is_empty() {
                    b.error(path, message.0, message.1);
                }
                return changed;
            }
        }
    }
    for (old, times) in data.replace.keys().zip(found) {
        if times == 0 {
            let short: String = old.chars().take(60).collect();
            b.warn(
                &format!("{path}/replace/{}", crate::edit::step(old)),
                format!("\"{short}\" was not found in the source of the diagram"),
                Some("the list of its diagrams (`diagrams`) gives the sources a file holds"),
            );
        }
    }
    crate::edit::several(b, path, name, n, count);
    changed
}

/// How far what is drawn anew may reach where there is nothing: from a
/// room to the other shapes of the slide, or to its edge.
fn free_room(tree: &Element, own: &Place, (w, h): (f64, f64)) -> Rect {
    let edge = w.min(h) * 0.05;
    let f = own.frame;
    let (mut l, mut t, mut r, mut b) = (
        edge.min(f.x),
        edge.min(f.y),
        (w - edge).max(f.right()),
        (h - edge).max(f.bottom()),
    );
    let mut others = Vec::new();
    for child in tree.elements() {
        let shape = if child.is(ns::MC, "AlternateContent") {
            child
                .child(ns::MC, "Choice")
                .and_then(|c| c.elements().next())
        } else {
            Some(child)
        };
        others.extend(shape.and_then(place_of).filter(|p| p.id != own.id));
    }
    // Up and down first: a title above is as wide as the slide.
    let gap = edge / 2.0;
    for o in others.iter().map(|o| o.frame) {
        if o.x < f.right() && o.right() > f.x {
            if o.bottom() <= f.y + 1.0 {
                t = t.max((o.bottom() + gap).min(f.y));
            } else if o.y >= f.bottom() - 1.0 {
                b = b.min((o.y - gap).max(f.bottom()));
            }
        }
    }
    for o in others.iter().map(|o| o.frame) {
        if o.y < b && o.bottom() > t {
            if o.right() <= f.x + 1.0 {
                l = l.max((o.right() + gap).min(f.x));
            } else if o.x >= f.right() - 1.0 {
                r = r.min((o.x - gap).max(f.right()));
            }
        }
    }
    Rect::new(l, t, r - l, b - t)
}

/// A message and how to help; an empty one if all is told already.
struct Wrong(String, Option<&'static str>);

#[allow(clippy::too_many_arguments)]
fn redrawn(
    b: &mut Builder,
    package: &mut Package,
    slide: &str,
    root: &mut Element,
    place: &Place,
    name: &str,
    data: &DiagramData,
    (found, budget): (&mut [usize], &mut Budget),
    path: &str,
) -> Result<(), Wrong> {
    let origin = place
        .tags
        .as_ref()
        .filter(|_| place.group)
        .and_then(|id| package.target(slide, id))
        .and_then(|part| Origin::read(package, &part, b.limits));
    let source = match (&data.source, &origin) {
        (Some(DiagramSource(new)), _) => new.clone(),
        (None, Some(o)) => o.source.clone(),
        (None, None) => {
            return Err(Wrong(
                "the file does not hold the source of this shape".into(),
                Some(
                    "give the whole diagram as \"source\", or the boxes of a SmartArt graphic as \"tree\"; diagrams newly drawn by Kheru keep their source",
                ),
            ));
        }
    };
    let source = rewritten(&source, &data.replace, found, budget).map_err(|TooLong| {
        Wrong(
            if budget.is_spent() {
                // Told for the whole request.
                String::new()
            } else {
                format!("the source of a diagram is limited to {MAX_SOURCE} bytes")
            },
            None,
        )
    })?;
    let room = origin
        .as_ref()
        .map_or(place.frame, |o| o.room_at(place.frame));
    let ink = Color::scheme(if origin.as_ref().is_some_and(|o| o.turned) {
        SchemeColor::Bg1
    } else {
        SchemeColor::Tx1
    });
    let usual = b.design;
    b.design = usual.as_mapped(root);
    let mut out = Vec::new();
    let before = b.errors.len();
    // Were texts changed in PowerPoint since? They would come back.
    let mut by_hand = false;
    if let Some(o) = &origin {
        let old = DiagramEl {
            source: DiagramSource(o.source.clone()),
            ..DiagramEl::default()
        };
        let drawn = b.trial(|b| {
            let mut out = Vec::new();
            b.diagram(&old, room, ink, path, &mut out);
            words_of(&out)
        });
        if let Some(tree) = crate::edit::tree(root) {
            find(tree, 0, &mut |s| {
                if props(s).and_then(|p| p.attr("id")) == Some(&place.id) {
                    by_hand = !drawn.is_empty() && words_in(s) != drawn;
                }
            });
        }
    }
    let new = DiagramEl {
        source: DiagramSource(source),
        alt: data.alt.clone(),
        ..DiagramEl::default()
    };
    // One that had its full size gets it again if there is room for that.
    let ample = Rect::new(0.0, 0.0, 1.0e5, 1.0e5);
    let size = |b: &mut Builder, e: &DiagramEl, room: Rect| {
        b.trial(|b| {
            let mut out = Vec::new();
            b.diagram(e, room, ink, path, &mut out);
            out.pop().map_or((0.0, 0.0), |s| (s.frame.w, s.frame.h))
        })
    };
    // Its text stays as large as it was: on a slide with room it was set
    // larger than usual. That alone is no reason to leave the room.
    let mut zoom = 1.0;
    if let Some(o) = &origin {
        let old = DiagramEl {
            source: DiagramSource(o.source.clone()),
            ..DiagramEl::default()
        };
        let usual = size(b, &old, ample).0;
        if usual > 0.0 {
            zoom = (place.frame.w / usual).clamp(1.0, crate::diagram::MOST_ZOOM);
        }
    }
    let mut room = room;
    let mut wider = false;
    if let Some(o) = &origin {
        let old = DiagramEl {
            source: DiagramSource(o.source.clone()),
            ..DiagramEl::default()
        };
        let full = size(b, &old, ample).0 <= place.frame.w * 1.02;
        if full && size(b, &new, room).0 < size(b, &new, ample).0 * 0.98 {
            let slide = (b.design.size.width, b.design.size.height);
            if let Some(tree) = crate::edit::tree(root) {
                room = free_room(tree, place, slide);
                wider = true;
            }
        }
    }
    b.zoom = if wider { 1.0 } else { zoom };
    b.diagram(&new, room, ink, path, &mut out);
    b.zoom = 1.0;
    if let (true, Some(shape)) = (wider, out.first_mut()) {
        // It stays about where it was.
        let (f, p) = (shape.frame, place.frame);
        let near = |middle: f64, long: f64, from: f64, to: f64| {
            (middle - long / 2.0).min(to - long).max(from)
        };
        let x = near(p.x + p.w / 2.0, f.w, room.x, room.right());
        let y = near(p.y + p.h / 2.0, f.h, room.y, room.bottom());
        crate::scale::Fit::new(f, (Some(x), Some(y)), (None, None)).apply(&mut out);
        if let Some(shape) = out.first_mut()
            && let Some(origin) = &mut shape.origin
        {
            **origin = Origin::new(&origin.source, room, shape.frame, origin.turned);
        }
    }
    b.design = usual;
    let Some(mut shape) = out.pop().filter(|_| b.errors.len() == before) else {
        return Err(Wrong(String::new(), None));
    };
    name.clone_into(&mut shape.name);
    shape.named = true;
    shape.rotate = place.rotate;
    let most = ids(root)
        .iter()
        .filter_map(|i| i.parse::<u32>().ok())
        .max()
        .unwrap_or(1);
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
    .map_err(|e| Wrong(format!("the diagram cannot be drawn: {e}"), None))?;
    let mut group = holder
        .elements()
        .next()
        .cloned()
        .ok_or_else(|| Wrong("the diagram cannot be drawn".into(), None))?;
    if let Some(p) = group
        .elements_mut()
        .find(|e| e.local().starts_with("nv"))
        .and_then(|e| e.child_mut(ns::P, "cNvPr"))
    {
        // Effects and links go on to mean it.
        p.set_attr("id", place.id.clone());
    }
    let old = crate::edit::tree(root)
        .and_then(|t| exchange(t, &place.id, &group, 0))
        .ok_or_else(|| Wrong("the shape cannot be exchanged".into(), None))?;
    let mut gone = ids(&old);
    gone.remove(&place.id);
    let mut held = false;
    root.walk(&mut |e| {
        held |= matches!(e.local(), "spTgt" | "bldP" | "bldGraphic" | "bldDgm")
            && e.attr("spid").is_some_and(|id| gone.contains(id));
        // Paragraphs, letters and the bars of a chart are no more, either.
        held |= e.is(ns::P, "spTgt")
            && e.attr("spid") == Some(&place.id)
            && e.elements()
                .any(|c| matches!(c.local(), "txEl" | "graphicEl" | "subSp" | "oleChartEl"));
    });
    if held {
        return Err(Wrong(
            "effects of the slide move single parts of the shape, which is drawn anew".into(),
            Some(
                "take the effects off with \"still\" in a change before, and give new ones with \"animate\"",
            ),
        ));
    }
    let_go(root, &gone, 0);
    if !place.group {
        // Effects on the whole stay. How a text or chart is built up is
        // nothing a group of shapes can have.
        unbuild(root, &place.id, 0);
    }
    // What only the old one needed goes with it.
    let mut rels = Vec::new();
    crate::edit::rels_of(&old, &mut rels, 0);
    let unused: BTreeSet<String> = rels
        .into_iter()
        .filter(|id| !crate::edit::uses_rel(root, id, 0))
        .collect();
    package.rels_mut(slide).retain(|r| !unused.contains(&r.id));
    if by_hand {
        b.warn(
            path,
            "texts of the diagram were changed in the file; drawn anew from its source, it does not have them",
            Some("make the same changes in the source"),
        );
    }
    let described = place.alt.as_deref().is_some_and(|a| !a.trim().is_empty());
    if data.alt.is_none() && described && origin.is_none() {
        b.warn(
            path,
            "the old description goes; the diagram is described by its words",
            Some("give a new one as \"alt\""),
        );
    }
    Ok(())
}

/// A diagram a file holds, with what it was drawn from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptDiagram {
    /// The slide it is on, counted from 1.
    pub slide: usize,
    /// The name of its shape, by which a change names it.
    pub name: String,
    /// The notation it was drawn from, if Kheru drew it.
    pub source: Option<String>,
    /// The boxes, if it is a SmartArt graphic.
    pub tree: Option<Vec<BoxNode>>,
}

/// What is wrong with a file that is only looked at.
pub(crate) fn failed(mut p: Problem) -> Failure {
    p.path = String::new();
    p.message = p.message.replace("the template", "the file");
    p.hint = p.hint.map(|h| h.replace("the template", "the file"));
    Failure {
        problems: vec![crate::tidy(p)],
    }
}

/// The diagrams of a presentation: those Kheru drew, with their sources,
/// and the SmartArt graphics, with their boxes. Others, and those whose
/// shapes were taken apart, are not among them.
pub fn diagrams(pptx: &[u8], limits: &Limits) -> Result<Vec<KeptDiagram>, Failure> {
    let deadline = limits.max_time.map(|t| std::time::Instant::now() + t);
    let file = crate::template::read(
        pptx,
        &limits.package,
        true,
        crate::template::Wanted::default(),
        deadline,
    )
    .map_err(failed)?;
    // Reading a part stops when the time is over, not only between slides.
    let mut limits = limits.clone();
    limits.package.deadline = limits.package.deadline.or(deadline);
    let limits = &limits;
    let mut out = Vec::new();
    let mut bytes = 0usize;
    // The tags many groups may share, each read once.
    let mut origins: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut known: BTreeMap<String, Option<(usize, Vec<BoxNode>)>> = BTreeMap::new();
    for (i, part) in file.slides.iter().enumerate() {
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            return Err(failed(Problem::new("", "the file takes too long to read")));
        }
        let root = file.package.xml(part, &limits.package).map_err(|e| {
            failed(Problem::new(
                "",
                format!("slide {} cannot be read: {e}", i + 1),
            ))
        })?;
        let Some(tree) = root.path(ns::P, &["cSld", "spTree"]) else {
            continue;
        };
        find(tree, 0, &mut |shape| {
            if let Some(data) = crate::smart::data_part(&file.package, part, shape) {
                if bytes > limits.max_input_bytes {
                    return;
                }
                // Many slides may show the same one.
                let read = known.entry(data).or_insert_with_key(|data| {
                    let root = file.package.xml(data, &limits.package).ok()?;
                    let boxes = crate::smart::boxes(&root)?;
                    Some((weight(&boxes), boxes))
                });
                if let Some((heavy, boxes)) = read {
                    bytes += *heavy;
                    out.push(KeptDiagram {
                        slide: i + 1,
                        name: name_of(shape),
                        source: None,
                        tree: Some(boxes.clone()),
                    });
                }
                return;
            }
            let origin = tags_of(shape)
                .filter(|_| shape.is(ns::P, "grpSp") && bytes <= limits.max_input_bytes)
                .and_then(|id| file.package.target(part, id))
                .and_then(|t| {
                    let read = |t: &String| Some(Origin::read(&file.package, t, limits)?.source);
                    origins.entry(t).or_insert_with_key(read).clone()
                });
            if let Some(source) = origin {
                bytes += source.len();
                out.push(KeptDiagram {
                    slide: i + 1,
                    name: name_of(shape),
                    source: Some(source),
                    tree: None,
                });
            }
        });
    }
    if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
        return Err(failed(Problem::new("", "the file takes too long to read")));
    }
    Ok(out)
}

fn name_of(shape: &Element) -> String {
    props(shape)
        .and_then(|p| p.attr("name"))
        .unwrap_or_default()
        .to_owned()
}

/// About how many bytes boxes take when they are printed.
fn weight(boxes: &[BoxNode]) -> usize {
    boxes
        .iter()
        .map(|b| b.name.len() + 40 + weight(&b.children))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_exchanged_side_by_side() {
        let replace = [("A", "B"), ("B", "A"), ("AB", "x")]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .into();
        let mut found = [0; 3];
        let out = rewritten("A B AB ä", &replace, &mut found, &mut Budget::new(1 << 20));
        assert_eq!(out.ok().as_deref(), Some("B A x ä"));
        assert_eq!(found, [1, 1, 1]);
    }

    #[test]
    fn a_source_in_json_stays_json() {
        let replace = BTreeMap::from([("Pack".to_owned(), "\"Ship\"\n".to_owned())]);
        let mut found = [0];
        let out = rewritten(
            r#"{"a": [{"Pack": "Pack it"}]}"#,
            &replace,
            &mut found,
            &mut Budget::new(1 << 20),
        )
        .ok()
        .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v, json!({"a": [{"Pack": "\"Ship\"\n it"}]}));
    }
}
