//! Icons in a line of text follow it when the text of a file is changed.
//!
//! An icon lies over a gap in the line, as a shape of its own that stands
//! behind the shape with the text. So where the gaps are is measured before
//! the changes and after them, and every icon goes as far as its gap went.
//! One whose gap is no more goes with it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::{Element, Node};

use crate::layout::Builder;

/// How the shapes that lie over gaps are called.
pub(crate) const NAME: &str = "Icon in text";
/// How deep groups are looked through.
const DEPTH: usize = 300;
/// The most gaps of a slide that are looked at.
const MOST: u32 = 10_000;
/// How long measuring a slide may take.
const TIME: Duration = Duration::from_secs(10);

/// Where gaps are on the slide, by their numbers.
type Places = BTreeMap<u32, (f64, f64)>;

/// The gaps of a text, and the icons that lie over them.
struct Host {
    gaps: Vec<u32>,
    icons: Vec<String>,
}

/// The icons of a slide that ride on its texts.
pub(crate) struct Riders {
    hosts: Vec<Host>,
    /// Nothing if the slide could not be measured.
    before: Option<Places>,
}

/// Whether a run is the gap for an icon: a dot that is not seen, and wide.
pub(crate) fn is_gap(run: &Element) -> bool {
    run.is(ns::A, "r")
        && run
            .child(ns::A, "rPr")
            .is_some_and(|p| p.attr("spc").is_some() && p.child(ns::A, "noFill").is_some())
        && run
            .child(ns::A, "t")
            .is_some_and(|t| t.text().chars().eq([crate::text::GAP_SIGN]))
}

fn props(shape: &Element) -> Option<&Element> {
    shape
        .elements()
        .find(|e| e.local().starts_with("nv"))
        .and_then(|e| e.child(ns::P, "cNvPr"))
}

/// The number of a shape, if it is such an icon.
fn icon(shape: &Element) -> Option<&str> {
    let p = props(shape)?;
    p.attr("name")
        .filter(|n| n.starts_with(NAME))
        .and(p.attr("id"))
}

/// Numbers the gaps below an element.
fn number(e: &mut Element, next: &mut u32, out: &mut Vec<u32>, depth: usize) {
    if is_gap(e) {
        if *next < MOST
            && let Some(p) = e.child_mut(ns::A, "rPr")
        {
            p.set_attr(kheru_view::GAP, next.to_string());
            out.push(*next);
            *next += 1;
        }
        return;
    }
    if depth < DEPTH {
        for c in e.elements_mut() {
            number(c, next, out, depth + 1);
        }
    }
}

/// Finds the texts with gaps of a tree of shapes or a group.
fn hosts_in(parent: &mut Element, next: &mut u32, out: &mut Vec<Host>, depth: usize) {
    if depth > DEPTH {
        return;
    }
    let mut open: Option<Host> = None;
    for shape in parent.elements_mut() {
        if let Some(id) = icon(shape) {
            if let Some(host) = &mut open {
                host.icons.push(id.to_owned());
            }
            continue;
        }
        out.extend(open.take().filter(|h| !h.icons.is_empty()));
        if shape.is(ns::P, "grpSp") {
            hosts_in(shape, next, out, depth + 1);
            continue;
        }
        let mut gaps = Vec::new();
        number(shape, next, &mut gaps, 0);
        open = (!gaps.is_empty()).then_some(Host {
            gaps,
            icons: Vec::new(),
        });
    }
    out.extend(open.take().filter(|h| !h.icons.is_empty()));
}

/// Where the gaps are when the slide looks like this.
fn measured(package: &mut Package, part: &str, root: &Element) -> Option<Places> {
    let old = package.get(part)?.data.clone();
    package.get_mut(part)?.data = root.to_document().into_bytes();
    let limits = kheru_view::Limits {
        max_time: TIME,
        ..kheru_view::Limits::default()
    };
    let places = kheru_view::gaps(package, part, &limits).ok();
    if let Some(p) = package.get_mut(part) {
        p.data = old;
    }
    places
}

impl Riders {
    /// Looks for icons in the texts of a slide. Marks their gaps until
    /// [`Self::follow`] is called.
    pub(crate) fn of(package: &mut Package, part: &str, root: &mut Element) -> Option<Self> {
        let mut any = false;
        root.walk(&mut |e| {
            any |= e.is(ns::P, "cNvPr") && e.attr("name").is_some_and(|n| n.starts_with(NAME));
        });
        if !any {
            return None;
        }
        let mut hosts = Vec::new();
        hosts_in(crate::edit::tree(root)?, &mut 0, &mut hosts, 0);
        if hosts.is_empty() {
            unmark(root, 0);
            return None;
        }
        let before = measured(package, part, root);
        Some(Self { hosts, before })
    }

    /// Lets the icons follow their texts.
    pub(crate) fn follow(
        self,
        b: &mut Builder,
        package: &mut Package,
        part: &str,
        root: &mut Element,
        path: &str,
    ) {
        let mut there: BTreeSet<u32> = BTreeSet::new();
        root.walk(&mut |e| {
            if e.is(ns::A, "rPr")
                && let Some(n) = e.attr(kheru_view::GAP).and_then(|n| n.parse().ok())
            {
                there.insert(n);
            }
        });
        let after = if there.is_empty() {
            None
        } else {
            measured(package, part, root)
        };
        unmark(root, 0);
        let way = |gap: &u32| {
            let (from, to) = (self.before.as_ref()?.get(gap)?, after.as_ref()?.get(gap)?);
            Some((to.0 - from.0, to.1 - from.1))
        };
        let far = |(x, y): (f64, f64)| x.abs() > 0.02 || y.abs() > 0.02;
        let (mut gone, mut lost) = (BTreeSet::new(), false);
        for host in &self.hosts {
            if host.gaps.len() != host.icons.len() {
                // Somebody took icons away or put some there.
                if host.gaps.iter().all(|g| !there.contains(g)) {
                    gone.extend(host.icons.iter().cloned());
                } else {
                    lost |= host.gaps.iter().any(|g| way(g).is_none_or(far));
                }
                continue;
            }
            for (gap, id) in host.gaps.iter().zip(&host.icons) {
                if !there.contains(gap) {
                    gone.insert(id.clone());
                } else if let Some(d) = way(gap) {
                    if far(d)
                        && let Some(tree) = crate::edit::tree(root)
                    {
                        shift(tree, id, d, 0);
                    }
                } else {
                    lost = true;
                }
            }
        }
        if !gone.is_empty() {
            if let Some(tree) = crate::edit::tree(root) {
                without(tree, &gone, 0);
            }
            forget(root, &gone, 0);
            crate::redraw::let_go(root, &gone, 0);
            b.warn(
                path,
                "the icons that stood in the old text are gone with it",
                None,
            );
        }
        if lost {
            b.warn(
                path,
                "icons in a text that was changed may stand beside their gaps",
                Some("look at the slide, and move them in PowerPoint if need be"),
            );
        }
    }
}

/// Takes the numbers away again.
fn unmark(e: &mut Element, depth: usize) {
    if e.is(ns::A, "rPr") {
        e.remove_attr(kheru_view::GAP);
    } else if depth < DEPTH {
        e.elements_mut().for_each(|c| unmark(c, depth + 1));
    }
}

/// Moves a shape by this much on the slide. Says whether it was found.
fn shift(parent: &mut Element, id: &str, (dx, dy): (f64, f64), depth: usize) -> bool {
    if depth > DEPTH {
        return false;
    }
    for shape in parent.elements_mut() {
        let this = props(shape).and_then(|p| p.attr("id")) == Some(id);
        let group = shape.is(ns::P, "grpSp");
        if !this && !group {
            continue;
        }
        let Some(frame) = shape
            .elements_mut()
            .find(|e| matches!(e.local(), "spPr" | "grpSpPr"))
            .and_then(|p| p.child_mut(ns::A, "xfrm"))
        else {
            continue;
        };
        if this {
            if let Some(off) = frame.child_mut(ns::A, "off") {
                for (key, by) in [("x", dx), ("y", dy)] {
                    let old = off.attr(key).and_then(|v| v.parse::<i64>().ok());
                    if let Some(old) = old {
                        let new = old.saturating_add((by * 12_700.0).round() as i64);
                        off.set_attr(key, new.to_string());
                    }
                }
            }
            return true;
        }
        // Within a group the way is another one: it may be turned, mirrored
        // and scaled.
        let turn = frame.attr("rot").and_then(|v| v.parse::<f64>().ok());
        let (sin, cos) = (-turn.unwrap_or(0.0) / 60_000.0).to_radians().sin_cos();
        let (mut x, mut y) = (dx * cos - dy * sin, dx * sin + dy * cos);
        let yes = |key: &str| matches!(frame.attr(key), Some("1" | "true"));
        if yes("flipH") {
            x = -x;
        }
        if yes("flipV") {
            y = -y;
        }
        let side = |name: &str, key: &str| {
            let size = frame.child(ns::A, name)?.attr(key)?.parse::<f64>().ok()?;
            (size > 0.0).then_some(size)
        };
        let scale = |key: &str| Some(side("chExt", key)? / side("ext", key)?);
        let d = (
            x * scale("cx").unwrap_or(1.0),
            y * scale("cy").unwrap_or(1.0),
        );
        if shift(shape, id, d, depth + 1) {
            return true;
        }
    }
    false
}

/// Takes shapes away.
fn without(parent: &mut Element, gone: &BTreeSet<String>, depth: usize) {
    parent.children.retain(|n| {
        !matches!(n, Node::Element(e)
            if props(e).and_then(|p| p.attr("id")).is_some_and(|id| gone.contains(id)))
    });
    if depth < DEPTH {
        for group in parent.elements_mut().filter(|e| e.is(ns::P, "grpSp")) {
            without(group, gone, depth + 1);
        }
    }
}

/// Takes the effects of shapes that are gone out of the timeline.
fn forget(root: &mut Element, gone: &BTreeSet<String>, depth: usize) {
    for id in gone {
        crate::redraw::unbuild(root, id, 0);
    }
    if depth > 3 {
        return;
    }
    root.children.retain_mut(|n| {
        let Node::Element(e) = n else { return true };
        if !e.is(ns::P, "timing") {
            forget(e, gone, depth + 1);
            return true;
        }
        prune(e, gone, 0);
        // What moves nothing any more is no timeline.
        let mut any = false;
        e.walk(&mut |e| any |= e.is(ns::P, "spTgt") || e.is(ns::P, "sldTgt"));
        any
    });
}

/// Takes away the effects of these shapes, and whatever holds nothing then.
/// Says whether the element is still needed.
fn prune(e: &mut Element, gone: &BTreeSet<String>, depth: usize) -> bool {
    if depth > DEPTH {
        return true;
    }
    if e.is(ns::P, "par")
        && e.child(ns::P, "cTn")
            .is_some_and(|c| c.attr("presetClass").is_some())
    {
        let (mut own, mut other) = (false, false);
        e.walk(&mut |t| {
            if t.is(ns::P, "spTgt") {
                let is = t.attr("spid").is_some_and(|id| gone.contains(id));
                own |= is;
                other |= !is;
            }
        });
        return other || !own;
    }
    let holds = |e: &Element| {
        e.child(ns::P, "cTn")
            .is_some_and(|c| c.child(ns::P, "childTnLst").is_some())
    };
    let (was, held) = (e.elements().next().is_some(), holds(e));
    e.children.retain_mut(|n| match n {
        Node::Element(c) => prune(c, gone, depth + 1),
        Node::Text(_) => true,
    });
    match e.local() {
        "childTnLst" => !was || e.elements().next().is_some(),
        "par" | "seq" | "excl" => !held || holds(e),
        _ => true,
    }
}
