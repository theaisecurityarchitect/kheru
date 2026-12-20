//! Effects for what a slide of a file holds already. The shapes are read as
//! far as an effect has to know them; the timeline is written as for a new
//! slide and put behind what the slide plays already.

use std::collections::{BTreeMap, BTreeSet};

use kheru_ooxml::chart::{Chart, PlotKind, Series};
use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::{Fill, Geometry, Line};
use kheru_ooxml::ns;
use kheru_ooxml::xml::{Attr, Element, Node, XmlWriter};

use crate::layout::Builder;
use crate::model::Change;
use crate::motion::{NS_P14, Start};
use crate::scene::{Ph, PhKind, Rect, Shape, ShapeKind, TableShape, TextShape};
use crate::template::Template;
use crate::text::{Para, Run, RunKind, Text};

/// The most series of a chart and points of a series that are counted. A
/// slide plays fewer effects.
const MAX_STEPS: usize = 5_000;
/// The most points of all charts of a slide that effects are given to.
const MAX_POINTS: usize = 200_000;
/// The most names that are kept for hints.
const MAX_NAMES: usize = 200;
const NS_DECORATIVE: &str = "http://schemas.microsoft.com/office/drawing/2017/decorative";
/// What the prefixes mean in what is written here.
const NAMES: [(&str, &str); 5] = [
    ("xmlns:p", ns::P),
    ("xmlns:a", ns::A),
    ("xmlns:r", ns::R),
    ("xmlns:mc", ns::MC),
    ("xmlns:p14", NS_P14),
];

/// Gives the shapes of a slide the effects a change asks for. Says whether
/// the slide was changed.
pub(crate) fn enliven(
    b: &mut Builder,
    file: &mut Template,
    part: &str,
    root: &mut Element,
    (n, path): (usize, &str),
    change: &Change,
    stored: &mut BTreeMap<usize, String>,
) -> bool {
    if change.animate.is_empty() && change.build.is_none() {
        return false;
    }
    let before = b.errors.len();
    let moving = moving(root);
    let mut ids = Vec::new();
    let mut shapes = Vec::new();
    let mut charts = Charts::default();
    for e in on_the_slide(root) {
        if b.spent() {
            return false;
        }
        // A chart is looked into only where an effect has to know it.
        let asked = change.build.is_some()
            || crate::edit::shape_name(e).is_some_and(|n| change.animate.contains_key(n));
        let seen = asked.then_some(&mut charts);
        let Some((id, shape)) = read(b, file, part, e, seen) else {
            continue;
        };
        ids.push(id);
        shapes.push(shape);
    }
    if charts.points > MAX_POINTS {
        b.error(
            path,
            format!("the charts of slide {n} have more than {MAX_POINTS} points to count"),
            Some("animate other shapes, or the chart on a slide of its own"),
        );
        return false;
    }
    let known: Vec<String> = shapes
        .iter()
        .take(MAX_NAMES)
        .map(|s| s.name.chars().take(80).collect())
        .collect();
    // They come in the order they lie on the slide, unless `order` says
    // something else.
    let mut asked: Vec<(usize, &String)> = Vec::new();
    let mut grouped = None;
    for name in change.animate.keys() {
        if b.spent() {
            return false;
        }
        let at = format!("{path}/animate/{}", crate::edit::step(name));
        let mut found = (0..shapes.len()).filter(|i| shapes[*i].name == *name);
        let Some(first) = found.next() else {
            let grouped = grouped.get_or_insert_with(|| in_groups(root));
            if grouped.contains(name.as_str()) {
                b.error(
                    &at,
                    "the shape lies in a group, and a group moves as one",
                    Some("animate the group by its name"),
                );
            } else {
                crate::edit::no_shape(b, &at, name, n, &known);
            }
            continue;
        };
        if found.next().is_some() {
            b.warn(
                &at,
                format!("slide {n} has several shapes of this name; the first one is animated"),
                Some("give the shapes different names in PowerPoint's selection pane"),
            );
        }
        if moving.contains(&ids[first]) {
            b.error(
                &at,
                "the shape has effects already",
                Some("take the effects off the slide with \"still\": true, and give all that it is to play"),
            );
            continue;
        }
        asked.push((first, name));
    }
    asked.sort_unstable();
    for (i, name) in asked {
        let at = format!("{path}/animate/{}", crate::edit::step(name));
        shapes[i].path.clone_from(&at);
        b.animate(&change.animate[name], &mut shapes, &[i], &at);
    }
    b.find_triggers(&mut shapes, &[]);
    if let Some(spec) = &change.build {
        // What plays already is left as it is.
        for (id, shape) in ids.iter().zip(&mut shapes) {
            shape.unseen |= moving.contains(id);
        }
        b.build_up(spec, &mut shapes, &format!("{path}/build"));
    }
    b.settle_effects(&mut shapes, path);
    if b.errors.len() > before || shapes.iter().all(|s| s.effects.is_empty()) {
        return false;
    }
    if has_sequence(root) && starts_by_itself(&mut shapes) {
        b.warn(
            path,
            "the slide has effects already, which play first; the new ones begin with a click",
            None,
        );
    }
    let clips = crate::motion::heard(None, &shapes);
    let package = &mut file.package;
    let Some(sounds) = crate::edit::store_sounds(b, package, part, clips, stored, path) else {
        return false;
    };
    let all: Vec<(u32, &Shape)> = ids.iter().copied().zip(&shapes).collect();
    let mut w = XmlWriter::document();
    w.start("p:sld");
    for (name, uri) in NAMES {
        w.attr(name, uri);
    }
    crate::timeline::write_one(&mut w, &all, &sounds, true);
    w.end();
    let made = kheru_ooxml::xml::parse(w.finish().as_bytes(), &b.limits.package);
    let timing = made.ok().and_then(|mut m| {
        m.children.drain(..).find_map(|n| match n {
            Node::Element(e) if e.is(ns::P, "timing") => Some(e),
            _ => None,
        })
    });
    let Some(timing) = timing else { return false };
    match put(root, timing) {
        Ok(()) => {
            in_two_forms(root);
            true
        }
        Err(why) => {
            b.error(
                path,
                format!("the effects slide {n} has cannot be gone on with: {why}"),
                Some("take them off with \"still\": true, and give all that it is to play"),
            );
            false
        }
    }
}

/// The shapes that lie on the slide itself, each in its newer form.
fn on_the_slide(root: &Element) -> impl Iterator<Item = &Element> {
    let tree = root.path(ns::P, &["cSld", "spTree"]);
    tree.into_iter()
        .flat_map(Element::elements)
        .filter_map(|e| {
            let e = if e.is(ns::MC, "AlternateContent") {
                let forms = e.elements().filter(|f| f.is(ns::MC, "Choice"));
                forms.flat_map(Element::elements).next()?
            } else {
                e
            };
            crate::edit::is_shape(e).then_some(e)
        })
}

/// The names of the shapes that lie in groups.
fn in_groups(root: &Element) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for group in on_the_slide(root).filter(|e| e.is(ns::P, "grpSp")) {
        for e in group.elements() {
            e.walk(&mut |e| {
                if crate::edit::is_shape(e)
                    && let Some(name) = crate::edit::shape_name(e)
                {
                    out.insert(name.to_owned());
                }
            });
        }
    }
    out
}

/// The numbers of the shapes the slide moves already.
fn moving(root: &Element) -> BTreeSet<u32> {
    timing_of(root).map(moving_in).unwrap_or_default()
}

/// The numbers of the shapes a timeline moves.
fn moving_in(timing: &Element) -> BTreeSet<u32> {
    fn look(e: &Element, moves: bool, out: &mut BTreeSet<u32>) {
        let kinds = [
            "set",
            "anim",
            "animClr",
            "animEffect",
            "animMotion",
            "animRot",
            "animScale",
        ];
        let moves = moves || e.ns.as_ref() == ns::P && kinds.contains(&e.local());
        if moves && e.is(ns::P, "spTgt") {
            out.extend(e.attr("spid").and_then(|v| v.parse::<u32>().ok()));
        }
        for c in e.elements() {
            look(c, moves, out);
        }
    }
    let mut out = BTreeSet::new();
    look(timing, false, &mut out);
    out
}

/// The timeline of a slide, also one that stands in two forms.
fn timing_of(root: &Element) -> Option<&Element> {
    root.elements().find_map(|e| {
        if e.is(ns::MC, "AlternateContent") {
            return e
                .elements()
                .flat_map(Element::elements)
                .find(|e| e.is(ns::P, "timing"));
        }
        e.is(ns::P, "timing").then_some(e)
    })
}

/// What an effect has to know about a shape, and its number.
fn read(
    b: &Builder,
    file: &Template,
    part: &str,
    e: &Element,
    charts: Option<&mut Charts>,
) -> Option<(u32, Shape)> {
    let nv = e.elements().find(|c| c.local().starts_with("nv"))?;
    let c = nv.child(ns::P, "cNvPr")?;
    let id = c.attr("id")?.parse().ok()?;
    let kind = match e.local() {
        "cxnSp" => ShapeKind::Line {
            line: Box::new(Line::none()),
            preset: "line",
            flip_h: false,
            flip_v: false,
            bend: None,
            ends: [None; 2],
        },
        "sp" => ShapeKind::Text(Box::new(text_shape(b, e, nv))),
        "graphicFrame" => match charts.and_then(|c| c.read(b, file, part, e)) {
            Some(chart) => ShapeKind::Chart(Box::new(chart), None),
            None => ShapeKind::Table(TableShape {
                columns: Vec::new(),
                rows: Vec::new(),
                header: false,
                footer: false,
                ph: None,
            }),
        },
        // A picture has no more to say than a group: it comes as a whole.
        _ => ShapeKind::Group(Vec::new()),
    };
    let name = crate::edit::shape_name(e).unwrap_or_default();
    let mut shape = Shape::new(name, Rect::new(0.0, 0.0, 0.0, 0.0), kind);
    shape.named = !name.is_empty();
    shape.alt = c.attr("descr").map(str::to_owned);
    shape.unseen = c.attr("hidden").is_some_and(|v| matches!(v, "1" | "true"));
    let props = nv.child(ns::P, "nvPr");
    let plays = |e: &Element| {
        let kinds = ["videoFile", "audioFile", "wavAudioFile", "quickTimeFile"];
        e.ns.as_ref() == ns::A && kinds.contains(&e.local())
    };
    if let Some(props) = props.filter(|p| p.elements().any(plays)) {
        let mut marks = Vec::new();
        props.walk(&mut |e| {
            if marks.len() < crate::media::MAX_BOOKMARKS && e.is(NS_P14, "bmk") {
                let at = e.attr("time").and_then(|t| t.parse().ok()).unwrap_or(0);
                marks.extend(e.attr("name").map(|n| (n.to_owned(), at)));
            }
        });
        shape.clip = Some(marks);
    }
    c.walk(&mut |e| {
        shape.decorative |=
            e.is(NS_DECORATIVE, "decorative") && e.attr("val").is_none_or(|v| v != "0");
    });
    Some((id, shape))
}

fn text_shape(b: &Builder, e: &Element, nv: &Element) -> TextShape {
    let ph = nv.path(ns::P, &["nvPr", "ph"]).map(|ph| Ph {
        kind: match ph.attr("type") {
            Some("title") => PhKind::Title,
            Some("ctrTitle") => PhKind::CenterTitle,
            Some("subTitle") => PhKind::SubTitle,
            Some("dt") => PhKind::Date,
            Some("ftr") => PhKind::Footer,
            Some("sldNum") => PhKind::SlideNumber,
            _ => PhKind::Body,
        },
        idx: 0,
        bare: false,
    });
    // Something of its own counts, and without it what the style names.
    let seen = |of: Option<&Element>, style: &str| -> bool {
        let kinds = ["solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
        let own = of.and_then(|o| {
            o.elements().find_map(|f| match f.local() {
                "noFill" => Some(false),
                k if kinds.contains(&k) => Some(true),
                _ => None,
            })
        });
        own.unwrap_or_else(|| {
            let style = e.child(ns::P, "style").and_then(|s| s.child(ns::A, style));
            style.is_some_and(|s| s.attr("idx").is_some_and(|i| i != "0"))
        })
    };
    let look = e.child(ns::P, "spPr");
    let level = b.design.other.clone();
    let para = |p: &Element| {
        let at = p.child(ns::A, "pPr").and_then(|p| p.attr("lvl"));
        let depth = at.and_then(|l| l.parse().ok()).unwrap_or(0u8).min(8);
        let mut runs = Vec::new();
        for r in p.elements() {
            let kind = match r.local() {
                "r" => RunKind::Text,
                "br" => RunKind::Break,
                // A number or a formula: something is there.
                "fld" | "m" | "AlternateContent" => RunKind::SlideNumber,
                _ => continue,
            };
            let text = r.child(ns::A, "t").map(Element::text).unwrap_or_default();
            runs.push(Run {
                kind,
                text,
                style: level.chars.clone(),
                link: None,
            });
        }
        Para {
            level: depth,
            depth,
            style: level.para.clone(),
            runs,
            base: level.clone(),
        }
    };
    let body = e.child(ns::P, "txBody");
    let paras = body
        .into_iter()
        .flat_map(|t| t.children_named(ns::A, "p"))
        .map(para)
        .collect();
    let ink = Color::rgb(0, 0, 0);
    TextShape {
        text: Text {
            paras,
            ..Text::empty()
        },
        ph,
        inherit_frame: true,
        geometry: Geometry::rect(),
        fill: seen(look, "fillRef").then_some(Fill::Solid(ink)),
        line: seen(look.and_then(|l| l.child(ns::A, "ln")), "lnRef")
            .then(|| Line::solid(ink, kheru_ooxml::units::Emu(12_700))),
        effects: None,
    }
}

/// The charts of a slide that were looked into.
#[derive(Default)]
struct Charts {
    /// How many points each series of a chart has, by the part of the chart.
    seen: BTreeMap<String, Vec<usize>>,
    /// The points of all frames together.
    points: usize,
}

impl Charts {
    /// A chart with as many series and points as the one a frame shows.
    fn read(&mut self, b: &Builder, file: &Template, part: &str, e: &Element) -> Option<Chart> {
        let data = e.path(ns::A, &["graphic", "graphicData"])?;
        let id = data.child(ns::C, "chart")?.attr_ns(ns::R, "id")?;
        let target = file.package.target(part, id)?;
        if !self.seen.contains_key(&target) {
            let root = file.package.xml(&target, &b.limits.package).ok()?;
            let mut series = Vec::new();
            root.walk(&mut |e| {
                if !e.is(ns::C, "ser") || series.len() >= MAX_STEPS {
                    return;
                }
                let mut points = 0;
                e.walk(&mut |c| {
                    if c.is(ns::C, "ptCount") {
                        let count = c.attr("val").and_then(|v| v.parse().ok());
                        points = points.max(count.unwrap_or(0));
                    }
                });
                series.push(points.min(MAX_STEPS));
            });
            self.seen.insert(target.clone(), series);
        }
        let series = self.seen.get(&target)?;
        self.points += series.iter().sum::<usize>() + series.len();
        if self.points > MAX_POINTS {
            // That is an error; nothing more is kept.
            return None;
        }
        let series = series.iter().map(|points| Series {
            values: vec![None; *points],
            ..Series::default()
        });
        Some(Chart::new(PlotKind::Pie, Vec::new(), series.collect()))
    }
}

fn is_node(e: &Element, kind: &str) -> bool {
    e.is(ns::P, "cTn") && e.attr("nodeType") == Some(kind)
}

fn holds_node(e: &Element, kind: &str) -> bool {
    let mut found = false;
    e.walk(&mut |e| found |= is_node(e, kind));
    found
}

/// Whether the slide plays something in an order already.
fn has_sequence(root: &Element) -> bool {
    timing_of(root).is_some_and(|t| holds_node(t, "mainSeq"))
}

/// Lets the first of the new effects wait for a click, if it does not.
fn starts_by_itself(shapes: &mut [Shape]) -> bool {
    let effects = shapes.iter_mut().flat_map(|s| &mut s.effects);
    let first = effects
        .filter(|e| e.on.is_none())
        .min_by_key(|e| (e.order, e.seq));
    match first {
        Some(e) if e.start != Start::Click => {
            e.start = Start::Click;
            true
        }
        _ => false,
    }
}

fn node_of<'a>(e: &'a mut Element, kind: &str) -> Option<&'a mut Element> {
    if is_node(e, kind) {
        return Some(e);
    }
    let next = e.elements_mut().find(|c| holds_node(c, kind))?;
    node_of(next, kind)
}

/// Says itself what its prefixes mean.
fn declared(mut e: Element) -> Node {
    for (name, uri) in NAMES {
        if !e.attrs.iter().any(|a| a.name == name) {
            e.attrs.push(Attr {
                name: name.into(),
                ns: None,
                value: uri.into(),
            });
        }
    }
    Node::Element(e)
}

/// Calls `f` for an element and all within.
fn each(e: &mut Element, f: &mut dyn FnMut(&mut Element)) {
    f(e);
    for c in e.elements_mut() {
        each(c, f);
    }
}

/// Leaves of a timeline that stands in two forms the one for PowerPoint,
/// which [`in_two_forms`] brings into two again.
fn in_one_form(root: &mut Element) {
    let newer = |e: &Element| {
        e.is(ns::MC, "AlternateContent")
            && e.elements().any(|f| {
                f.is(ns::MC, "Choice")
                    && f.attr("Requires") == Some("p14")
                    && f.child(ns::P, "timing").is_some()
            })
    };
    for n in &mut root.children {
        if let Node::Element(both) = n
            && newer(both)
        {
            let forms = both.elements_mut().filter(|f| f.is(ns::MC, "Choice"));
            let timing = forms
                .flat_map(|f| f.children.drain(..))
                .find_map(|n| match n {
                    Node::Element(e) if e.is(ns::P, "timing") => Some(e),
                    _ => None,
                });
            if let Some(timing) = timing {
                *n = declared(timing);
            }
        }
    }
}

/// Puts a timeline that holds more than the first version of the format
/// knows, such as what waits for bookmarks, into two forms: the second one
/// is for programs that know nothing of it.
fn in_two_forms(root: &mut Element) {
    let waits = |e: &Element| {
        let mut found = false;
        e.walk(&mut |e| found |= e.is(NS_P14, "bmkTgt"));
        found
    };
    let newer = |a: &Attr| a.ns.as_deref() == Some(NS_P14);
    let holds_newer = |e: &Element| {
        let mut found = false;
        e.walk(&mut |e| found |= e.ns.as_ref() == NS_P14 || e.attrs.iter().any(newer));
        found
    };
    let Some(at) = root
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.is(ns::P, "timing") && holds_newer(e)))
    else {
        return;
    };
    let Node::Element(new) = root.children.remove(at) else {
        return;
    };
    let mut old = new.clone();
    each(&mut old, &mut |e| {
        e.attrs.retain(|a| !newer(a));
        if e.is(ns::P, "childTnLst") {
            e.children
                .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::P, "seq") && waits(e)));
        }
    });
    // Its build list must name only what still moves.
    let moving = moving_in(&old);
    if let Some(list) = old.child_mut(ns::P, "bldLst") {
        list.children.retain(|n| {
            matches!(n, Node::Element(e) if e.attr("spid").and_then(|v| v.parse().ok())
                .is_some_and(|id| moving.contains(&id)))
        });
        if list.children.is_empty() {
            old.children
                .retain(|n| !matches!(n, Node::Element(e) if e.is(ns::P, "bldLst")));
        }
    }
    let form = |name: &str, attrs: Vec<Attr>, e: Element| {
        Node::Element(Element {
            name: format!("mc:{name}"),
            ns: ns::MC.into(),
            attrs,
            children: vec![Node::Element(e)],
        })
    };
    let needs = Attr {
        name: "Requires".into(),
        ns: None,
        value: "p14".into(),
    };
    let both = Element {
        name: "mc:AlternateContent".into(),
        ns: ns::MC.into(),
        attrs: Vec::new(),
        children: vec![
            form("Choice", vec![needs], new),
            form("Fallback", Vec::new(), old),
        ],
    };
    root.children.insert(at, declared(both));
}

/// Puts a timeline on a slide, behind what it plays already.
fn put(root: &mut Element, mut new: Element) -> Result<(), &'static str> {
    if timing_of(root).is_none() {
        // It stands behind the transition, before what is for later versions.
        let before = ["cSld", "clrMapOvr", "transition"];
        let at = root.children.iter().rposition(|n| {
            matches!(n, Node::Element(e) if e.is(ns::MC, "AlternateContent")
                || before.iter().any(|b| e.is(ns::P, b)))
        });
        let at = at.map_or(0, |i| i + 1);
        root.children.insert(at, declared(new));
        return Ok(());
    }
    in_one_form(root);
    let Some(old) = root.child_mut(ns::P, "timing") else {
        return Err("they stand in two forms");
    };
    // Every step of a timeline has a number of its own.
    let mut last = 0u32;
    old.walk(&mut |e| {
        if e.is(ns::P, "cTn") {
            last = last.max(e.attr("id").and_then(|v| v.parse().ok()).unwrap_or(0));
        }
    });
    if last > i32::MAX as u32 / 2 {
        return Err("their numbers are too high");
    }
    each(&mut new, &mut |e| {
        let key = match e.local() {
            "cTn" => "id",
            "tn" => "val",
            _ => return,
        };
        if let Some(v) = e.attr(key).and_then(|v| v.parse::<u32>().ok()) {
            e.set_attr(key, (v + last).to_string());
        }
    });
    let built = new.child(ns::P, "bldLst").into_iter();
    let built = built.flat_map(Element::elements);
    let built: BTreeSet<String> = built
        .filter_map(|e| Some(e.attr("spid")?.to_owned()))
        .collect();
    let within = |e: &mut Element, kind: &str| -> Option<Vec<Node>> {
        let list = node_of(e, kind)?.child_mut(ns::P, "childTnLst")?;
        Some(std::mem::take(&mut list.children))
    };
    if holds_node(old, "mainSeq") {
        let steps = within(&mut new, "mainSeq").unwrap_or_default();
        let sequence = node_of(old, "mainSeq").ok_or("their order cannot be read")?;
        if sequence.child(ns::P, "childTnLst").is_none() {
            return Err("their order cannot be read");
        }
        if let Some(list) = sequence.child_mut(ns::P, "childTnLst") {
            list.children.extend(steps.into_iter().filter_map(node));
        }
    }
    let rest = within(&mut new, "tmRoot").unwrap_or_default();
    let has = holds_node(old, "mainSeq");
    let list = node_of(old, "tmRoot")
        .and_then(|e| e.child_mut(ns::P, "childTnLst"))
        .ok_or("their beginning cannot be read")?;
    let (mut first, mut later) = (Vec::new(), Vec::new());
    for n in rest {
        match n {
            Node::Element(e) if holds_node(&e, "mainSeq") => {
                if !has {
                    first.push(declared(e));
                }
            }
            n => later.extend(node(n)),
        }
    }
    list.children.splice(0..0, first);
    list.children.extend(later);
    // How text and charts are built up, once for each shape.
    if let Some(made) = new.child_mut(ns::P, "bldLst") {
        let made: Vec<Node> = std::mem::take(&mut made.children);
        let made = made.into_iter().filter_map(node);
        if let Some(list) = old.child_mut(ns::P, "bldLst") {
            list.children.retain(|n| {
                !matches!(n, Node::Element(e) if e.attr("spid").is_some_and(|s| built.contains(s)))
            });
            list.children.extend(made);
        } else {
            let mut list = Element::new("p:bldLst", ns::P);
            list.children.extend(made);
            let at = old
                .children
                .iter()
                .position(|n| matches!(n, Node::Element(e) if e.is(ns::P, "tnLst")));
            old.children.insert(at.map_or(0, |i| i + 1), declared(list));
        }
    }
    Ok(())
}

fn node(n: Node) -> Option<Node> {
    match n {
        Node::Element(e) => Some(declared(e)),
        Node::Text(_) => None,
    }
}
