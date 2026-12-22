//! Reads the design of an existing presentation or template: its size,
//! theme, text styles and layouts with their placeholders.
//!
//! The file itself is kept and written out again with new slides, so that
//! everything in it that Kheru does not understand (pictures on the master,
//! effects, embedded fonts) stays as it is. What is read here is only what
//! is needed to place content and to measure text.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use kheru_ooxml::color::{Color, SchemeColor, contrast, luminance};
use kheru_ooxml::drawing::{Fill, Gradient, GradientKind, Shadow};
use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::theme::Theme;
use kheru_ooxml::xml::{Element, Node};
use kheru_ooxml::{Limits as PackageLimits, ns};

use crate::decode::Problem;
use crate::design::{Design, LayoutDef, PhDef, Tokens};
use crate::model::{Align, Layout, SlideSize, VAlign};
use crate::scene::{Ph, PhKind, Rect};
use crate::text::{CharStyle, FontRef, LevelStyle, Marker, ParaStyle};

/// The most layouts read from a template.
pub const MAX_LAYOUTS: usize = 200;
/// The most slide masters of a template.
const MAX_MASTERS: usize = 50;
/// The most placeholders one master or layout may hold.
pub const MAX_PLACEHOLDERS: usize = 100;
/// The most slides a file that is read may hold.
pub const MAX_FILE_SLIDES: usize = 10_000;
/// The most elements of formatting that are copied from the file for one
/// placeholder or one text.
pub const MAX_COPIED_NODES: usize = 2_000;

const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

const CT_MASTER: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml";

const EMU_PER_PT: f64 = 12_700.0;

fn problem(message: impl Into<String>) -> Problem {
    Problem::new("/template", message)
}

/// A number as a file writes it. What is not a real number is none.
fn number(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn pt(el: &Element, name: &str) -> Option<f64> {
    number(el.attr(name)?).map(|v| v / EMU_PER_PT)
}

/// Whether an element and all below it are at most `most` elements.
pub(crate) fn is_small(el: &Element, most: usize) -> bool {
    fn count(el: &Element, left: &mut usize) -> bool {
        if *left == 0 {
            return false;
        }
        *left -= 1;
        el.elements().all(|c| count(c, left))
    }
    let mut left = most;
    count(el, &mut left)
}

/// The mean colours of pictures that fill letters, by their parts.
struct Letters {
    known: RefCell<HashMap<String, Option<[u8; 3]>>>,
    /// How many pixels may still be looked at.
    left: Cell<u64>,
    deadline: Option<std::time::Instant>,
}

impl Letters {
    fn new(deadline: Option<std::time::Instant>) -> Self {
        Self {
            known: RefCell::default(),
            left: Cell::new(kheru_view::MAX_LETTER_PIXELS),
            deadline,
        }
    }

    /// The mean colour of a picture that a part refers to.
    fn color(
        &self,
        package: &Package,
        part: &str,
        id: &str,
        limits: &PackageLimits,
    ) -> Option<[u8; 3]> {
        let name = package.target(part, id)?;
        let mut known = self.known.borrow_mut();
        if let Some(color) = known.get(&name) {
            return *color;
        }
        let look = || {
            let picture = package.get(&name)?;
            let info = kheru_ooxml::image::sniff(&picture.data, 20_000, limits).ok()?;
            let pixels = u64::from(info.width) * u64::from(info.height);
            let late = self
                .deadline
                .is_some_and(|d| std::time::Instant::now() >= d);
            let left = self.left.get().checked_sub(pixels).filter(|_| !late)?;
            self.left.set(left);
            kheru_view::mean(&picture.data, &info)
        };
        let color = look();
        known.insert(name, color);
        color
    }

    /// A list style as it is read here: letters that are filled with a
    /// picture have its mean colour.
    fn plain(
        &self,
        list: &Element,
        package: &Package,
        part: &str,
        limits: &PackageLimits,
    ) -> Element {
        let mut list = list.clone();
        kheru_view::plain_letters(&mut list, &mut |id| self.color(package, part, id, limits));
        list
    }
}

/// The styles of the nine list levels, as far as an element sets them.
fn apply_levels(list: Option<&Element>, levels: &mut [LevelStyle]) {
    let Some(list) = list else { return };
    for el in list.elements() {
        let local = el.local();
        let index = match local {
            "defPPr" => continue,
            _ => match local
                .strip_prefix("lvl")
                .and_then(|r| r.strip_suffix("pPr"))
            {
                Some(n) => match n.parse::<usize>() {
                    Ok(n) if (1..=9).contains(&n) => n - 1,
                    _ => continue,
                },
                None => continue,
            },
        };
        if let Some(level) = levels.get_mut(index) {
            apply_level(el, level);
        }
    }
}

fn apply_level(el: &Element, level: &mut LevelStyle) {
    let para = &mut level.para;
    match el.attr("algn") {
        Some("l") => para.align = Align::Left,
        Some("ctr") => para.align = Align::Center,
        Some("r") => para.align = Align::Right,
        Some("just" | "dist") => para.align = Align::Justify,
        _ => {}
    }
    if let Some(v) = pt(el, "marL") {
        para.margin = v.clamp(0.0, 4000.0);
    }
    if let Some(v) = pt(el, "indent") {
        para.indent = v.clamp(-4000.0, 4000.0);
    }
    if let Some(v) = el.attr("rtl") {
        para.rtl = v == "1" || v == "true";
    }
    // The run properties come first: spacing in percent refers to the size.
    if let Some(run) = el.child(ns::A, "defRPr") {
        let chars = &mut level.chars;
        if let Some(sz) = run.attr("sz").and_then(number) {
            chars.size = (sz / 100.0).clamp(1.0, 4000.0);
        }
        if let Some(b) = run.attr("b") {
            chars.bold = b == "1" || b == "true";
        }
        if let Some(i) = run.attr("i") {
            chars.italic = i == "1" || i == "true";
        }
        if let Some(cap) = run.attr("cap") {
            chars.upper = cap == "all";
            chars.smallcaps = cap == "small";
        }
        if let Some(spc) = run.attr("spc").and_then(number) {
            chars.tracking = (spc / 100.0).clamp(-100.0, 100.0);
        }
        if let Some(color) = run.child(ns::A, "solidFill").and_then(Color::parse_child) {
            chars.color = color;
        }
        // Of a gradient the colour in its middle stands for all.
        if let Some(stops) = run.path(ns::A, &["gradFill", "gsLst"]) {
            let from_middle = |e: &&Element| {
                let at = e.attr("pos").and_then(number).unwrap_or(0.0);
                (at - 50_000.0).abs() as u64
            };
            let middle = stops.elements().min_by_key(from_middle);
            chars.color = middle.and_then(Color::parse_child).unwrap_or(chars.color);
        }
        if let Some(line) = run.child(ns::A, "ln") {
            chars.outline = line.child(ns::A, "solidFill").and_then(Color::parse_child);
        }
        // Letters that are not filled show the colour of their outline.
        if run.child(ns::A, "noFill").is_some()
            && let Some(color) = chars.outline
        {
            chars.color = color;
        }
        if let Some(face) = run.child(ns::A, "latin").and_then(|l| l.attr("typeface")) {
            chars.font = match face {
                "+mj-lt" => FontRef::Heading,
                "+mn-lt" => FontRef::Body,
                other if !other.is_empty() && other.len() <= 64 => FontRef::Named(other.to_owned()),
                _ => chars.font.clone(),
            };
        }
    }
    let size = level.chars.size;
    let space = |el: &Element| -> Option<f64> {
        if let Some(p) = el.child(ns::A, "spcPts") {
            let v = number(p.attr("val")?)?;
            return Some((v / 100.0).clamp(0.0, 1000.0));
        }
        let p = el.child(ns::A, "spcPct")?;
        let v = number(p.attr("val")?.trim_end_matches('%'))?;
        Some((v / 100_000.0 * size * 1.2).clamp(0.0, 1000.0))
    };
    for child in el.elements() {
        match child.local() {
            "spcBef" => para.before = space(child).unwrap_or(para.before),
            "spcAft" => para.after = space(child).unwrap_or(para.after),
            "lnSpc" => {
                if let Some(v) = child
                    .child(ns::A, "spcPct")
                    .and_then(|p| p.attr("val"))
                    .and_then(|v| number(v.trim_end_matches('%')))
                {
                    para.leading = (v / 100_000.0).clamp(0.5, 5.0);
                }
            }
            "buNone" => para.marker = Marker::None,
            "buChar" => {
                if let Some(c) = child
                    .attr("char")
                    .filter(|c| !c.is_empty() && c.chars().count() <= 4)
                {
                    para.marker = Marker::Char(c.to_owned());
                }
            }
            // The scheme is not kept: only that there is a marker matters
            // for measuring, and the template's own numbering stays in use.
            "buAutoNum" => para.marker = Marker::Number("arabicPeriod", 1),
            "buClr" => para.marker_color = Color::parse_child(child),
            _ => {}
        }
    }
}

fn start_level() -> LevelStyle {
    LevelStyle {
        chars: CharStyle {
            font: FontRef::Body,
            size: 18.0,
            bold: false,
            italic: false,
            chosen: false,
            outline: None,
            color: Color::scheme(SchemeColor::Tx1),
            underline: false,
            strike: false,
            upper: false,
            smallcaps: false,
            tracking: 0.0,
            baseline: 0,
            highlight: None,
            lang: None,
        },
        para: ParaStyle {
            align: Align::Left,
            margin: 0.0,
            indent: 0.0,
            marker: Marker::None,
            marker_color: None,
            before: 0.0,
            after: 0.0,
            leading: 1.0,
            exact: false,
            rtl: false,
        },
    }
}

/// A placeholder as a master or layout declares it.
#[derive(Clone)]
struct RawPh {
    kind: PhKind,
    /// Written without a type: a placeholder for any content.
    bare: bool,
    idx: u32,
    name: String,
    frame: Option<Rect>,
    insets: [Option<f64>; 4],
    anchor: Option<VAlign>,
    fill: Option<Fill>,
    list: Option<Element>,
}

/// What a placeholder is filled with, if it says so.
fn own_fill(sp: &Element) -> Option<Fill> {
    let unknown = || Fill::Pattern("pct50", Color::rgb(0, 0, 0), Color::rgb(255, 255, 255));
    let of = |pr: &Element| {
        pr.elements().find_map(|e| match e.local() {
            "noFill" => Some(Fill::None),
            "solidFill" => Some(Color::parse_child(e).map_or_else(unknown, Fill::Solid)),
            "gradFill" => Some(gradient(e).map_or_else(unknown, Fill::Gradient)),
            "blipFill" | "pattFill" | "grpFill" => Some(unknown()),
            _ => None,
        })
    };
    sp.child(ns::P, "spPr").and_then(of).or_else(|| {
        let style = sp.path(ns::P, &["style"])?.child(ns::A, "fillRef")?;
        (style.attr("idx") != Some("0"))
            .then(|| Color::parse_child(style).map_or_else(unknown, Fill::Solid))
    })
}

fn gradient(el: &Element) -> Option<Gradient> {
    let mut stops: Vec<(u32, Color)> = el
        .child(ns::A, "gsLst")?
        .elements()
        .take(100)
        .filter_map(|g| {
            let at = number(g.attr("pos")?)?.clamp(0.0, 100_000.0);
            Some((at as u32, Color::parse_child(g)?))
        })
        .collect();
    stops.sort_by_key(|s| s.0);
    let kind = match el.child(ns::A, "lin") {
        Some(lin) => GradientKind::Linear(
            lin.attr("ang")
                .and_then(number)
                .map_or(0, |a| a.clamp(-21_600_000.0, 21_600_000.0) as i32),
        ),
        None => GradientKind::Radial,
    };
    (!stops.is_empty()).then_some(Gradient { stops, kind })
}

fn raw_placeholders(
    root: &Element,
    plain: &dyn Fn(&Element) -> Element,
) -> Result<Vec<RawPh>, Problem> {
    let mut out = Vec::new();
    let Some(tree) = root.path(ns::P, &["cSld", "spTree"]) else {
        return Ok(out);
    };
    for sp in tree
        .elements()
        .filter(|e| e.is(ns::P, "sp") || e.is(ns::P, "pic"))
    {
        let nv = sp
            .elements()
            .find(|e| matches!(e.local(), "nvSpPr" | "nvPicPr"));
        let Some(ph) = nv.and_then(|nv| nv.path(ns::P, &["nvPr", "ph"])) else {
            continue;
        };
        let (kind, bare) = match ph.attr("type") {
            Some("title") => (PhKind::Title, false),
            Some("ctrTitle") => (PhKind::CenterTitle, false),
            Some("subTitle") => (PhKind::SubTitle, false),
            Some("body") => (PhKind::Body, false),
            Some("pic") => (PhKind::Picture, false),
            Some("chart") => (PhKind::Chart, false),
            Some("tbl") => (PhKind::Table, false),
            Some("dt") => (PhKind::Date, false),
            Some("ftr") => (PhKind::Footer, false),
            Some("sldNum") => (PhKind::SlideNumber, false),
            // No type means "obj": a placeholder for any content.
            None | Some("obj") => (PhKind::Body, true),
            // Media, diagrams and the like: nothing Kheru fills.
            Some(_) => continue,
        };
        let idx = ph.attr("idx").and_then(|v| v.parse().ok()).unwrap_or(0);
        let name = nv
            .and_then(|nv| nv.child(ns::P, "cNvPr"))
            .and_then(|c| c.attr("name"))
            .unwrap_or("Placeholder")
            .chars()
            .take(80)
            .collect();
        let frame = sp
            .path(ns::P, &["spPr"])
            .and_then(|pr| pr.child(ns::A, "xfrm"))
            .and_then(|x| {
                let (off, ext) = (x.child(ns::A, "off")?, x.child(ns::A, "ext")?);
                let r = Rect::new(pt(off, "x")?, pt(off, "y")?, pt(ext, "cx")?, pt(ext, "cy")?);
                (r.w >= 0.0 && r.h >= 0.0 && [r.x, r.y, r.w, r.h].iter().all(|v| v.abs() < 1.0e6))
                    .then_some(r)
            });
        let body = sp.child(ns::P, "txBody");
        let body_pr = body.and_then(|b| b.child(ns::A, "bodyPr"));
        let inset = |name: &str| {
            body_pr
                .and_then(|b| pt(b, name))
                .map(|v| v.clamp(0.0, 1000.0))
        };
        let anchor = body_pr
            .and_then(|b| b.attr("anchor"))
            .and_then(|a| match a {
                "t" => Some(VAlign::Top),
                "ctr" => Some(VAlign::Middle),
                "b" => Some(VAlign::Bottom),
                _ => None,
            });
        if out.len() >= MAX_PLACEHOLDERS {
            return Err(problem(format!(
                "a master or layout of the template has more than {MAX_PLACEHOLDERS} placeholders"
            )));
        }
        out.push(RawPh {
            kind,
            bare,
            idx,
            name,
            frame,
            fill: own_fill(sp),
            insets: [inset("lIns"), inset("tIns"), inset("rIns"), inset("bIns")],
            anchor,
            // A list style beyond any real one is not copied.
            list: body
                .and_then(|b| b.child(ns::A, "lstStyle"))
                .filter(|l| is_small(l, MAX_COPIED_NODES))
                .map(plain),
        });
    }
    Ok(out)
}

/// The kinds of master placeholder a layout placeholder inherits from.
fn family(kind: PhKind) -> PhKind {
    match kind {
        PhKind::Title | PhKind::CenterTitle => PhKind::Title,
        PhKind::Date | PhKind::Footer | PhKind::SlideNumber => kind,
        _ => PhKind::Body,
    }
}

struct Master {
    title: Vec<LevelStyle>,
    body: Vec<LevelStyle>,
    other: Vec<LevelStyle>,
    placeholders: Vec<RawPh>,
}

impl Master {
    fn resolve(&self, raw: &RawPh, size: SlideSize) -> PhDef {
        let parent = self
            .placeholders
            .iter()
            .find(|p| family(p.kind) == family(raw.kind));
        let mut levels = match family(raw.kind) {
            PhKind::Title => self.title.clone(),
            PhKind::Body => self.body.clone(),
            _ => self.other.clone(),
        };
        if let Some(p) = parent {
            apply_levels(p.list.as_ref(), &mut levels);
        }
        apply_levels(raw.list.as_ref(), &mut levels);
        let default_insets = [7.2, 3.6, 7.2, 3.6];
        let insets = [0, 1, 2, 3].map(|i| {
            raw.insets[i]
                .or_else(|| parent.and_then(|p| p.insets[i]))
                .unwrap_or(default_insets[i])
        });
        let frame = raw
            .frame
            .or_else(|| parent.and_then(|p| p.frame))
            .unwrap_or(Rect::new(
                size.width * 0.08,
                size.height * 0.25,
                size.width * 0.84,
                size.height * 0.6,
            ));
        PhDef {
            ph: Ph {
                kind: raw.kind,
                idx: raw.idx,
                bare: raw.bare,
            },
            name: raw.name.clone(),
            frame,
            levels,
            anchor: raw
                .anchor
                .or_else(|| parent.and_then(|p| p.anchor))
                .unwrap_or(VAlign::Top),
            insets,
            fill: raw
                .fill
                .clone()
                .or_else(|| parent.and_then(|p| p.fill.clone())),
        }
    }
}

/// What a layout is for, from its type, its name and its placeholders.
fn purpose(kind_attr: Option<&str>, name: &str, phs: &[PhDef]) -> Layout {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let count = |k: &[PhKind]| phs.iter().filter(|p| k.contains(&p.ph.kind)).count();
    let titles = count(&[PhKind::Title, PhKind::CenterTitle]);
    let bodies = count(&[PhKind::Body]);
    let pictures = count(&[PhKind::Picture]);
    if has(&["quote", "zitat"]) {
        return Layout::Quote;
    }
    // "Financial statement" is another thing.
    let mut words = name
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty());
    let first = words.find(|w| {
        !matches!(
            *w,
            "big" | "large" | "key" | "one" | "große" | "eine" | "zentrale"
        )
    });
    let single = !matches!(
        kind_attr,
        Some("title" | "twoObj" | "twoTxTwoObj" | "tbl" | "chart" | "picTx" | "blank")
    );
    if single && titles > 0 && matches!(first, Some("statement" | "aussage" | "kernaussage"))
        || single && titles > 0 && has(&["key message"])
    {
        return Layout::Statement;
    }
    if has(&["closing", "thank", "danke", "schluss", "ende", "end slide"]) {
        return Layout::Closing;
    }
    match kind_attr {
        Some("title") => return Layout::Title,
        Some("secHead") => return Layout::Section,
        Some("twoObj" | "twoTxTwoObj") if bodies >= 4 => return Layout::Comparison,
        Some("twoObj") => return Layout::TwoColumns,
        Some("twoTxTwoObj") => return Layout::Comparison,
        Some("titleOnly") => return Layout::TitleOnly,
        Some("blank") => return Layout::Blank,
        Some("picTx") => return Layout::Picture,
        Some("obj" | "tx") => return Layout::Text,
        // Not a layout with a title alone, which is asked for by that name.
        Some("chart") if titles > 0 && bodies == 0 => return Layout::Chart,
        Some("tbl") if titles > 0 && bodies == 0 => return Layout::Table,
        _ => {}
    }
    if count(&[PhKind::CenterTitle]) > 0
        || has(&["title slide", "titelfolie", "cover", "deckblatt"])
    {
        Layout::Title
    } else if has(&["section", "abschnitt", "kapitel", "divider", "trenn"]) {
        Layout::Section
    } else if pictures > 0 && titles > 0 {
        Layout::Picture
    } else if has(&["comparison", "vergleich"]) && bodies >= 4 {
        Layout::Comparison
    } else if titles > 0 && bodies >= 2 {
        Layout::TwoColumns
    } else if titles > 0 && bodies == 1 {
        Layout::Text
    } else if titles > 0 {
        Layout::TitleOnly
    } else {
        Layout::Blank
    }
}

/// The colour of a background element, as far as it is a plain one.
fn background(root: &Element) -> Option<Color> {
    let bg = root.path(ns::P, &["cSld", "bg"])?;
    if let Some(pr) = bg.child(ns::P, "bgPr") {
        return pr.child(ns::A, "solidFill").and_then(Color::parse_child);
    }
    bg.child(ns::P, "bgRef").and_then(Color::parse_child)
}

/// The first reference to a relationship that the part does not have.
fn unknown_ref<'e>(
    el: &'e Element,
    known: &std::collections::HashSet<&str>,
    depth: usize,
) -> Option<&'e str> {
    let has = |id: &str| known.contains(id);
    if let Some(a) = el
        .attrs
        .iter()
        .find(|a| a.ns.as_deref() == Some(ns::R) && !a.value.is_empty() && !has(&a.value))
    {
        return Some(&a.value);
    }
    // The parser limits the depth; this is a second fence.
    if depth > 512 {
        return None;
    }
    el.elements().find_map(|c| unknown_ref(c, known, depth + 1))
}

/// A template, read.
pub struct Template {
    /// The design.
    pub design: Design,
    /// The file, to be written out again with new slides.
    pub package: Package,
    /// The part that holds the presentation.
    pub presentation: String,
    /// The slides the file came with, in order.
    pub slides: Vec<String>,
    /// What was taken out of the file while it was read, to be told.
    pub warnings: Vec<Problem>,
    /// How many of the slides are the file's own; copies stand behind them.
    came: usize,
}

impl Template {
    /// Says which embedded objects the file holds as it is written, and
    /// where. `kept` are the slides that stay, or `None` if the file is a
    /// template, whose slides and old content go. The numbers of slides are
    /// those of the file as it came.
    pub fn told_objects(&self, kept: Option<&std::collections::HashSet<&str>>) -> Option<Problem> {
        let own: std::collections::HashSet<&str> = self.slides.iter().map(String::as_str).collect();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut held: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut sources: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut todo = vec![ROOT.to_owned()];
        while let Some(source) = todo.pop() {
            let Some(rels) = self.package.rels(&source) else {
                continue;
            };
            let top = source == ROOT || source == self.presentation;
            for rel in rels.iter().filter(|r| !r.external) {
                let goes = match kept {
                    Some(_) => false,
                    None => {
                        rel.rel_type == ns::rel::SLIDE
                            || top && crate::pptx::is_old_content(&rel.rel_type)
                    }
                };
                if goes || rel.rel_type == ns::rel::THUMBNAIL {
                    continue;
                }
                let Some(target) = self.package.target(&source, &rel.id) else {
                    continue;
                };
                if own.contains(target.as_str())
                    && !kept.is_some_and(|k| k.contains(target.as_str()))
                {
                    continue;
                }
                if holds_object(&self.package, &source, &rel.rel_type, &target) {
                    held.insert(target.clone());
                    sources.insert(source.clone());
                }
                if seen.insert(target.clone()) {
                    todo.push(target);
                }
            }
        }
        if held.is_empty() {
            return None;
        }
        let mut places: Vec<String> = Vec::new();
        for (i, slide) in self.slides.iter().enumerate() {
            if sources.contains(slide) {
                places.push(if i < self.came {
                    format!("slide {}", i + 1)
                } else {
                    "a copied slide".to_owned()
                });
            }
        }
        for source in sources.iter().filter(|s| !own.contains(s.as_str())) {
            places.push(source.chars().take(60).collect());
        }
        let more = places.len().saturating_sub(5);
        places.truncate(5);
        if more > 0 {
            places.push(format!("{more} more"));
        }
        Some(
            problem(format!(
                "the template holds {} embedded object(s), which are not looked into: {}",
                held.len(),
                places.join(", ")
            ))
            .hint("a double click opens such a file in its program; if you do not trust where it comes from, take it out in PowerPoint"),
        )
    }
}

/// Whether a part leads to a file of its own that a double click opens. The
/// workbook of a chart is its data and none; data that is kept in the closed
/// form of an object is one also for a chart.
fn holds_object(package: &Package, source: &str, rel_type: &str, target: &str) -> bool {
    let content = |name: &str| {
        package
            .get(name)
            .map(|p| p.content_type.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let kind = content(target);
    rel_type.ends_with("/oleObject")
        || kind.contains("oleobject")
        || (rel_type == ns::rel::PACKAGE || is_document(&kind))
            && !content(source).contains("chart")
}

/// Whether a part is a document of its own, as Word and Excel write them.
fn is_document(content: &str) -> bool {
    !content.ends_with("xml")
        && [
            "wordprocessingml",
            "spreadsheetml",
            "presentationml",
            "msword",
            "ms-word",
            "ms-excel",
            "ms-powerpoint",
        ]
        .iter()
        .any(|k| content.contains(k))
}

/// Takes the addresses out of a drawing in VML, the older kind that some
/// files keep beside an embedded object: pictures it would load, and links
/// that are not allowed. Only what can be clicked may name an address, and
/// only one that is allowed. A relationship that is used has to be one of
/// the drawing's `own` or, for such a link, one of `safe`; those are noted in
/// `used`. Returns whether anything went, and notes addresses in `led_to`.
fn close_vml(
    el: &mut Element,
    own: &std::collections::HashSet<&str>,
    safe: &std::collections::HashSet<&str>,
    used: &mut std::collections::HashSet<String>,
    led_to: &mut Vec<String>,
    depth: usize,
) -> bool {
    let before = el.attrs.len();
    let clickable = matches!(
        el.local().to_ascii_lowercase().as_str(),
        "shape"
            | "group"
            | "rect"
            | "roundrect"
            | "oval"
            | "line"
            | "polyline"
            | "arc"
            | "curve"
            | "image"
    );
    el.attrs.retain(|a| {
        if a.value.is_empty() {
            return true;
        }
        let name = a.name.rsplit(':').next().unwrap_or("").to_ascii_lowercase();
        if a.ns.as_deref() == Some(ns::R) || name == "relid" {
            let link = clickable && name == "href" && safe.contains(a.value.as_str());
            if link {
                used.insert(a.value.clone());
            }
            return link || own.contains(a.value.as_str());
        }
        let stays = match name.as_str() {
            "src" | "althref" => false,
            "href" => clickable && safe_address(&a.value),
            _ => true,
        };
        if !stays && !a.value.starts_with('#') {
            led_to.push(a.value.chars().take(60).collect());
            return false;
        }
        true
    });
    let mut changed = el.attrs.len() != before;
    // The parser limits the depth; this is a second fence.
    if depth < 512 {
        for child in el.elements_mut() {
            changed |= close_vml(child, own, safe, used, led_to, depth + 1);
        }
    }
    changed
}

/// What happens to a relationship of a file that is kept.
enum Policy {
    /// The target stays.
    Keep,
    /// The relationship is taken out; what it led to goes with it.
    Drop,
    /// The file is refused, with what it holds.
    Refuse(&'static str),
    /// A kind Kheru does not know.
    Unknown,
}

/// What is known to be plain content, by the type of the relationship.
/// Everything else could be something that runs or loads by itself when the
/// file is opened, so it is not carried into a file Kheru writes.
fn policy(rel_type: &str) -> Policy {
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/";
    const MICROSOFT: &str = "http://schemas.microsoft.com/office/";
    if let Some(kind) = rel_type.strip_prefix(OFFICE) {
        return match kind {
            "officeDocument"
            | "extended-properties"
            | "custom-properties"
            | "slideMaster"
            | "slideLayout"
            | "slide"
            | "notesMaster"
            | "notesSlide"
            | "handoutMaster"
            | "theme"
            | "themeOverride"
            | "presProps"
            | "viewProps"
            | "tableStyles"
            | "commentAuthors"
            | "comments"
            | "image"
            | "audio"
            | "video"
            | "chart"
            | "chartUserShapes"
            | "package"
            | "oleObject"
            | "font"
            | "tags"
            | "customXml"
            | "customXmlProps"
            | "diagramData"
            | "diagramLayout"
            | "diagramQuickStyle"
            | "diagramColors"
            | "vmlDrawing"
            | "legacyDiagramText"
            | "slideUpdateInfo"
            | "customData"
            | "customProperty"
            | "hyperlink" => Policy::Keep,
            "control" => Policy::Refuse("a control that runs when the file is opened"),
            _ => Policy::Unknown,
        };
    }
    if let Some(kind) = rel_type.strip_prefix(PACKAGE) {
        return match kind {
            "metadata/core-properties" | "metadata/thumbnail" => Policy::Keep,
            // A signature does not hold for a file that was changed.
            "digital-signature/origin"
            | "digital-signature/signature"
            | "digital-signature/certificate" => Policy::Drop,
            _ => Policy::Unknown,
        };
    }
    if let Some(kind) = rel_type.strip_prefix(MICROSOFT) {
        return match kind {
            "2007/relationships/media"
            | "2007/relationships/hdphoto"
            | "2007/relationships/diagramDrawing"
            | "2011/relationships/chartStyle"
            | "2011/relationships/chartColorStyle"
            | "2014/relationships/chartEx"
            | "2015/10/relationships/revisionInfo"
            | "2016/11/relationships/changesInfo"
            | "2017/06/relationships/model3d"
            | "2017/04/relationships/track"
            | "2018/10/relationships/comments"
            | "2018/10/relationships/authors"
            | "2020/02/relationships/classificationlabels"
            | "2011/relationships/inkXml" => Policy::Keep,
            // Macros, changes to the ribbon and panes of add-ins.
            "2006/relationships/vbaProject"
            | "2006/relationships/ui/extensibility"
            | "2007/relationships/ui/extensibility"
            | "2006/relationships/ui/userCustomization"
            | "2011/relationships/webextensiontaskpanes" => Policy::Drop,
            "2011/relationships/webextension" => {
                Policy::Refuse("an add-in that loads when the file is opened")
            }
            "2006/relationships/activeXControlBinary" => {
                Policy::Refuse("a control that runs when the file is opened")
            }
            _ => Policy::Unknown,
        };
    }
    Policy::Unknown
}

/// Whether a link leads to an address a presentation may link to.
fn safe_address(target: &str) -> bool {
    let lower = target.trim_start().to_ascii_lowercase();
    ["https://", "http://", "mailto:", "tel:"]
        .iter()
        .any(|s| lower.starts_with(s))
}

/// Whether what a click does stays inside the presentation.
fn safe_action(action: &str) -> bool {
    let lower = action.to_ascii_lowercase();
    lower.is_empty()
        || [
            "ppaction://hlinksldjump",
            "ppaction://hlinkshowjump",
            "ppaction://noaction",
            "ppaction://customshow",
            "ppaction://media",
        ]
        .iter()
        .any(|a| lower.starts_with(a))
}

fn is_link(el: &Element) -> bool {
    matches!(el.local(), "hlinkClick" | "hlinkHover" | "hlinkMouseOver")
}

/// Whether a relationship leads to a film at one of the places PowerPoint
/// plays films from. It is opened when it is played, not with the file.
fn is_web_film(rel: &kheru_ooxml::opc::Relationship) -> bool {
    rel.external && rel.rel_type == ns::rel::VIDEO && crate::media::web_film(&rel.target).is_some()
}

/// The first use of an outside address by something that is not a link, as
/// a picture that is loaded from there would be.
fn loads_from_outside<'e>(
    el: &'e Element,
    external: &std::collections::HashSet<&str>,
    films: &std::collections::HashSet<&str>,
    depth: usize,
) -> Option<&'e str> {
    let link = is_link(el);
    let film = el.is(ns::A, "videoFile");
    if let Some(a) = el.attrs.iter().find(|a| {
        let name = a.name.rsplit(':').next();
        a.ns.as_deref() == Some(ns::R)
            && (external.contains(a.value.as_str()) && !(link && name == Some("id"))
                || films.contains(a.value.as_str()) && !(film && name == Some("link")))
    }) {
        return Some(&a.value);
    }
    if depth > 512 {
        return None;
    }
    el.elements()
        .find_map(|c| loads_from_outside(c, external, films, depth + 1))
}

/// Takes out the links that lead to an address that is not allowed or that
/// start something, and web pages that lie in the file. Returns how many.
///
/// What of `bad` a link led to is taken out of `unused`.
fn strip_unsafe_links(
    el: &mut Element,
    bad: &std::collections::HashSet<&str>,
    unused: &mut std::collections::HashSet<&str>,
    depth: usize,
) -> usize {
    let mut count = 0;
    el.children.retain(|n| match n {
        Node::Element(c) if is_link(c) => {
            let leads_out = c.attr_ns(ns::R, "id").is_some_and(|id| {
                unused.remove(id);
                bad.contains(id)
            });
            let starts = !safe_action(c.attr("action").unwrap_or(""));
            count += usize::from(leads_out || starts);
            !(leads_out || starts)
        }
        // The page of a player, as Word keeps it with the picture of a
        // film: HTML that somebody else wrote.
        Node::Element(c) if c.local() == "webVideoPr" => {
            count += 1;
            false
        }
        _ => true,
    });
    if depth < 512 {
        for child in el.elements_mut() {
            count += strip_unsafe_links(child, bad, unused, depth + 1);
        }
    }
    count
}

/// The most pixels along a side of a bitmap inside an SVG of a template.
const MAX_SVG_BITMAP: u32 = 16_384;

/// Whether a part is a picture a program reads as SVG, whatever it is called.
fn is_svg(name: &str, content: &str, image: bool, data: &[u8]) -> bool {
    let start = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let end = name.len().saturating_sub(4);
    content.contains("svg")
        || name
            .get(end..)
            .is_some_and(|e| e.eq_ignore_ascii_case(".svg"))
        || image
            && (start.trim_ascii_start().starts_with(b"<")
                || start.starts_with(b"\xFF\xFE")
                || start.starts_with(b"\xFE\xFF"))
}

/// Whether a part could be taken for a sound or a film: one that says so, or
/// one among the media that does not say that it is a picture, or that looks
/// like a film whatever it says.
fn may_play(name: &str, content: &str, data: &[u8]) -> bool {
    let content = content.to_ascii_lowercase();
    content.starts_with("audio/")
        || content.starts_with("video/")
        || name.to_ascii_lowercase().contains("/media/")
            && (!content.starts_with("image/") || kheru_ooxml::clip::is_boxed(data))
}

/// A picture, a sound or a film without what is noted in it, by what it is
/// and not by what it is called. Other parts stay as they are. For a kind
/// that may hold notes nobody here can take out, its name comes back.
fn without_notes(
    mut data: Vec<u8>,
    name: &str,
    content: &str,
    limits: &PackageLimits,
) -> (Vec<u8>, Option<&'static str>) {
    use kheru_ooxml::{clip, notes};
    let content = content.to_ascii_lowercase();
    let image = content.starts_with("image/");
    // Who wrote subtitles may be noted between them.
    if content == ns::ct::SUBTITLES || data.starts_with(b"WEBVTT") {
        return match kheru_ooxml::subtitles::Subtitles::read(&data) {
            Ok(s) => (s.to_vtt().into_bytes(), None),
            Err(_) => (data, Some("subtitles that cannot be read")),
        };
    }
    let media = content.starts_with("audio/") || content.starts_with("video/");
    // A part of a kind of its own, such as a font or a workbook.
    if !image && !media && !name.to_ascii_lowercase().contains("/media/") {
        return (data, None);
    }
    if is_svg(name, &content, image, &data) {
        return (notes::plain_svg(data, limits), None);
    }
    if notes::is_film(&data) {
        notes::clear_film(&mut data);
        return (data, None);
    }
    if clip::sniff(&data).is_ok() {
        return (notes::plain_sound(data), None);
    }
    let at = |from: usize, word: &[u8]| data.get(from..).is_some_and(|d| d.starts_with(word));
    let left = if at(4, b"ftyp") {
        Some("HEIC")
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        Some("AVI")
    } else if at(0, b"\x30\x26\xB2\x75") {
        Some("WMV or WMA")
    } else if media {
        Some("a sound or film of another kind")
    } else {
        None
    };
    // One with more notes than are gone through may keep some of them.
    let (data, whole) = notes::plain_picture_or_less(data);
    let left = left.or((!whole).then_some("a TIFF with more parts than are gone through"));
    (data, left)
}

/// Takes out the SVG of pictures that use one of `bad`; the bitmap that
/// stands beside it stays. Returns how many there were.
fn strip_svg(el: &mut Element, bad: &std::collections::HashSet<&str>, depth: usize) -> usize {
    let mut count = 0;
    if el.is(ns::A, "blip") {
        for list in el.elements_mut().filter(|c| c.is(ns::A, "extLst")) {
            list.children.retain(|n| match n {
                Node::Element(ext) => {
                    let takes = ext.elements().any(|c| {
                        c.local() == "svgBlip"
                            && c.attr_ns(ns::R, "embed").is_some_and(|id| bad.contains(id))
                    });
                    count += usize::from(takes);
                    !takes
                }
                _ => true,
            });
        }
        el.children.retain(|n| {
            !matches!(n, Node::Element(c) if c.is(ns::A, "extLst") && c.elements().next().is_none())
        });
    }
    if depth < 512 {
        for child in el.elements_mut() {
            count += strip_svg(child, bad, depth + 1);
        }
    }
    count
}

/// Reads a part of the file as XML.
fn xml(package: &Package, name: &str, limits: &PackageLimits) -> Result<Element, Problem> {
    package.xml(name, limits).map_err(|e| {
        let name: String = name.chars().take(120).collect();
        problem(format!("{name} cannot be read: {e}"))
    })
}

fn fail(what: &str) -> Problem {
    problem(format!("the template has no {what}"))
}

fn too_late() -> Problem {
    problem("reading the template took too long")
}

/// Which colours of the theme are used for text and for backgrounds.
fn colors_of(map: &Element) -> Vec<(SchemeColor, SchemeColor)> {
    [
        (SchemeColor::Bg1, "bg1"),
        (SchemeColor::Tx1, "tx1"),
        (SchemeColor::Bg2, "bg2"),
        (SchemeColor::Tx2, "tx2"),
    ]
    .into_iter()
    .filter_map(|(slot, name)| Some((slot, SchemeColor::from_name(map.attr(name)?)?)))
    .collect()
}

impl Design {
    /// Finds out whether a design read from a file is a dark one, and which
    /// text goes on its panels.
    fn settle(&mut self, background: &Color) {
        self.dark = luminance(self.rgb(background)) < 0.2;
        let accent = self.rgb(&self.panel);
        self.on_panel = Color::rgb(255, 255, 255);
        let text = self.slot(SchemeColor::Tx1);
        if contrast([255, 255, 255], accent) < contrast(text, accent) {
            self.on_panel = Color::scheme(SchemeColor::Tx1);
        }
    }
}

/// Reads the design of one slide master with its layouts. `layouts` counts
/// the layouts of all masters.
fn master_design(
    package: &Package,
    master_name: &str,
    size: SlideSize,
    limits: &PackageLimits,
    layouts: &mut usize,
    letters: &Letters,
) -> Result<Design, Problem> {
    let deadline = letters.deadline;
    let master_xml = xml(package, master_name, limits)?;
    let theme_name = package
        .targets_by_type(master_name, ns::rel::THEME)
        .into_iter()
        .next()
        .ok_or_else(|| fail("theme"))?;
    let theme_part = package.get(&theme_name).ok_or_else(|| fail("theme"))?;
    let theme = Theme::parse(&theme_part.data, limits)
        .map_err(|e| problem(format!("the theme cannot be read: {e}")))?;

    // The colour map of the master says which theme colours are text and
    // which background.
    let color_map = master_xml
        .child(ns::P, "clrMap")
        .map(colors_of)
        .unwrap_or_default();

    let styles = master_xml.child(ns::P, "txStyles");
    let plain = |list: &Element| letters.plain(list, package, master_name, limits);
    let levels_of = |name: &str| {
        let mut levels = vec![start_level(); 9];
        let style = styles.and_then(|s| s.child(ns::P, name)).map(plain);
        apply_levels(style.as_ref(), &mut levels);
        levels
    };
    let mut title_levels = levels_of("titleStyle");
    title_levels[0].chars.font = match &title_levels[0].chars.font {
        // The title style of a master usually names the heading font; if it
        // names none, PowerPoint uses the heading font all the same.
        FontRef::Body
            if styles
                .and_then(|s| s.path(ns::P, &["titleStyle"]))
                .is_some_and(|t| t.path(ns::A, &["lvl1pPr", "defRPr", "latin"]).is_none()) =>
        {
            FontRef::Heading
        }
        other => other.clone(),
    };
    let master = Master {
        title: title_levels,
        body: levels_of("bodyStyle"),
        other: levels_of("otherStyle"),
        placeholders: raw_placeholders(&master_xml, &plain)?,
    };
    let master_bg = background(&master_xml).unwrap_or(Color::scheme(SchemeColor::Bg1));

    let layout_ids: Vec<&str> = master_xml
        .child(ns::P, "sldLayoutIdLst")
        .map(|l| {
            l.elements()
                .filter_map(|e| e.attr_ns(ns::R, "id"))
                .collect()
        })
        .unwrap_or_default();
    if layout_ids.is_empty() {
        return Err(fail("layouts"));
    }
    *layouts += layout_ids.len();
    if *layouts > MAX_LAYOUTS {
        return Err(problem(format!(
            "the template has more than {MAX_LAYOUTS} layouts"
        )));
    }

    let mut design = Design {
        name: theme.name.clone(),
        size,
        dark: false,
        title: master.resolve(
            &master
                .placeholders
                .iter()
                .find(|p| p.kind == PhKind::Title)
                .cloned()
                .unwrap_or(RawPh {
                    kind: PhKind::Title,
                    bare: false,
                    idx: 0,
                    name: "Title".into(),
                    frame: None,
                    insets: [None; 4],
                    anchor: None,
                    fill: None,
                    list: None,
                }),
            size,
        ),
        body: master.resolve(
            &master
                .placeholders
                .iter()
                .find(|p| p.kind == PhKind::Body)
                .cloned()
                .unwrap_or(RawPh {
                    kind: PhKind::Body,
                    bare: false,
                    idx: 1,
                    name: "Content".into(),
                    frame: None,
                    insets: [None; 4],
                    anchor: None,
                    fill: None,
                    list: None,
                }),
            size,
        ),
        other: master.other[0].clone(),
        code_font: crate::text::CODE_FONT.to_owned(),
        footers: master
            .placeholders
            .iter()
            .filter(|p| matches!(p.kind, PhKind::Date | PhKind::Footer | PhKind::SlideNumber))
            .map(|p| master.resolve(p, size))
            .collect(),
        layouts: Arc::default(),
        tokens: Tokens {
            margin: 54.0,
            gap: 24.0,
            radius: 8.0,
            scale: 1.0,
            card_shadow: false,
        },
        panel: Color::scheme(SchemeColor::Accent(1)),
        on_panel: Color::rgb(255, 255, 255),
        color_map,
        mapped: Vec::new(),
        turned: None,
        others: Vec::new(),
        place: 1,
        unusable: Vec::new(),
        // The effects of the template are its own and are not read.
        shadow: Some(Shadow::soft()),
        theme,
    };
    design.settle(&master_bg);
    // Measures follow the template: its margins and the size of its slides.
    let scale = crate::design::scale_of(size.width / 960.0, size.height / 540.0);
    design.tokens = Tokens {
        margin: design
            .body
            .frame
            .x
            .clamp(size.width * 0.02, size.width * 0.15),
        gap: 24.0 * scale,
        radius: 8.0 * scale,
        scale,
        card_shadow: false,
    };

    let mut layouts: Vec<LayoutDef> = Vec::new();
    for id in layout_ids {
        let Some(name) = package.target(master_name, id) else {
            continue;
        };
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            return Err(too_late());
        }
        let root = xml(package, &name, limits)?;
        if !root.is(ns::P, "sldLayout") {
            continue;
        }
        let raw = raw_placeholders(&root, &|list| letters.plain(list, package, &name, limits))?;
        let placeholders: Vec<PhDef> = raw.iter().map(|p| master.resolve(p, size)).collect();
        let title = root
            .child(ns::P, "cSld")
            .and_then(|c| c.attr("name"))
            .unwrap_or("Layout")
            .chars()
            .take(120)
            .collect::<String>();
        let own = root
            .path(ns::P, &["clrMapOvr"])
            .and_then(|o| o.child(ns::A, "overrideClrMapping"))
            .map(colors_of)
            .filter(|m| *m != design.color_map);
        let mapped = own.map(|map| {
            let known = design.mapped.iter().position(|d| d.color_map == map);
            // There are no more of them than layouts, whose number is
            // limited. What was read so far is not copied along.
            known.unwrap_or_else(|| {
                let aside = std::mem::take(&mut design.mapped);
                let mut other = Design {
                    color_map: map,
                    ..design.clone()
                };
                design.mapped = aside;
                other.settle(&master_bg);
                design.mapped.push(other);
                design.mapped.len() - 1
            })
        });
        let colors = mapped.and_then(|m| design.mapped.get(m)).unwrap_or(&design);
        let bg = background(&root);
        let on = colors.rgb(&bg.unwrap_or(master_bg));
        let ink = placeholders
            .iter()
            .find(|p| p.ph.kind == PhKind::Body)
            .or(placeholders.first())
            .map_or(Color::scheme(SchemeColor::Tx1), |p| p.level(0).chars.color);
        // If the layout's own text colour does not read on its background
        // (a picture may lie between them), free text takes black or white.
        let ink = if contrast(colors.rgb(&ink), on) >= 3.0 {
            ink
        } else if luminance(on) < 0.3 {
            Color::rgb(255, 255, 255)
        } else {
            Color::rgb(17, 24, 39)
        };
        layouts.push(LayoutDef {
            kind: purpose(root.attr("type"), &title, &placeholders),
            name: title,
            type_attr: "",
            footer: placeholders.iter().any(|p| {
                matches!(
                    p.ph.kind,
                    PhKind::Date | PhKind::Footer | PhKind::SlideNumber
                )
            }),
            placeholders,
            background: bg.or(Some(master_bg)),
            decor: Vec::new(),
            ink,
            part: Some(name),
            mapped,
        });
    }
    if layouts.is_empty() {
        return Err(fail("layouts"));
    }
    design.layouts = Arc::new(layouts);
    for other in &mut design.mapped {
        other.layouts = Arc::clone(&design.layouts);
    }
    Ok(design)
}

/// Which form of a design is wanted.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wanted {
    /// The number of the variant, counted from 1.
    pub variant: Option<u32>,
    /// The size of the slides.
    pub size: Option<SlideSize>,
}

/// The most forms of a design that are looked at.
const MAX_FORMS: usize = 200;

/// One form of a design: a variant in one size.
struct Form {
    variant: usize,
    size: (f64, f64),
    presentation: String,
}

/// The forms a design says it has, with how many variants they are.
fn forms(package: &Package, limits: &PackageLimits) -> Vec<Form> {
    const VARIANTS: &str = "http://schemas.microsoft.com/office/2011/relationships/themeVariants";
    const NS: &str = "http://schemas.microsoft.com/office/thememl/2012/main";
    let Some(list) = package
        .targets_by_type(ROOT, VARIANTS)
        .into_iter()
        .find(|p| package.contains(p))
    else {
        return Vec::new();
    };
    let Ok(root) = package.xml(&list, limits) else {
        return Vec::new();
    };
    let mut known: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for entry in root
        .child(NS, "themeVariantLst")
        .into_iter()
        .flat_map(|l| l.children_named(NS, "themeVariant"))
        .take(MAX_FORMS)
    {
        let Some(id) = entry.attr("vid") else {
            continue;
        };
        // The same variant stands there once for every size.
        let variant = known.iter().position(|k| *k == id).unwrap_or_else(|| {
            known.push(id);
            known.len() - 1
        }) + 1;
        let presentation = entry
            .attr_ns(ns::R, "id")
            .and_then(|id| package.target(&list, id))
            .and_then(|manager| presentation_of(package, &manager));
        if let (Some(presentation), Some(w), Some(h)) =
            (presentation, pt(entry, "cx"), pt(entry, "cy"))
        {
            out.push(Form {
                variant,
                size: (w, h),
                presentation,
            });
        }
    }
    out
}

/// The presentation beside the directory of a theme manager.
fn presentation_of(package: &Package, manager: &str) -> Option<String> {
    const MANAGER: &str = "application/vnd.openxmlformats-officedocument.thememanager+xml";
    const PRESENTATION: &str =
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
    let is = |name: &str, kind: &str| {
        package
            .get(name)
            .is_some_and(|p| p.content_type.eq_ignore_ascii_case(kind))
    };
    let up = manager.rsplitn(3, '/').nth(2)?;
    let name = format!("{up}/presentation.xml");
    (is(manager, MANAGER) && is(&name, PRESENTATION)).then_some(name)
}

/// A design saved by itself (.thmx) holds a presentation without slides,
/// but names the theme as its main part, and the same once more for every
/// variant and size. Makes the presentation that is wanted the main part,
/// as in a template; the others are left behind.
fn open_design(
    package: &mut Package,
    limits: &PackageLimits,
    wanted: Wanted,
) -> Result<(), Problem> {
    let wrong = |message: String| Problem::new("/variant", message);
    let first = package
        .targets_by_type(ROOT, ns::rel::OFFICE_DOCUMENT)
        .into_iter()
        .next()
        .and_then(|main| presentation_of(package, &main));
    let Some(first) = first else {
        return match wanted.variant {
            Some(_) => Err(wrong("the template has no variants".into())
                .hint("only a design saved by itself (.thmx) has them; leave \"variant\" out")),
            None => Ok(()),
        };
    };
    let mut name = first.clone();
    if wanted.variant.is_some() || wanted.size.is_some() {
        let forms = forms(package, limits);
        let most = forms.iter().map(|f| f.variant).max().unwrap_or(0).max(1);
        let number = wanted.variant.unwrap_or(1) as usize;
        if !(1..=most).contains(&number) {
            return Err(
                wrong(format!("the design has no variant {number}")).hint(if most == 1 {
                    "it has only one; leave \"variant\" out".to_owned()
                } else {
                    format!("give a number from 1 to {most}")
                }),
            );
        }
        let usual = xml(package, &first, limits)?
            .child(ns::P, "sldSz")
            .and_then(|s| Some((pt(s, "cx")?, pt(s, "cy")?)));
        let near =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0;
        let of = |size: Option<(f64, f64)>| {
            size.and_then(|size| {
                forms
                    .iter()
                    .find(|f| f.variant == number && near(f.size, size))
            })
        };
        let found = of(wanted.size.map(|s| (s.width, s.height)))
            .or_else(|| of(usual))
            .or_else(|| forms.iter().find(|f| f.variant == number));
        match found {
            Some(f) => name.clone_from(&f.presentation),
            None if number == 1 => {}
            None => {
                return Err(wrong(format!("variant {number} of the design is damaged"))
                    .hint("choose another one"));
            }
        }
    }
    package.rels_mut(ROOT).retain(|_| false);
    package.relate(ROOT, ns::rel::OFFICE_DOCUMENT, &name);
    Ok(())
}

/// What to say about a file that is encrypted.
#[cfg(feature = "password")]
fn locked(bytes: &[u8]) -> Option<&'static str> {
    office_lock::is_locked(bytes).then_some("the file is protected with a password")
}

/// The same without the crate that could look inside: the container of
/// encrypted files is that of the files before 2007 as well.
#[cfg(not(feature = "password"))]
fn locked(bytes: &[u8]) -> Option<&'static str> {
    bytes
        .starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        .then_some("the file is protected with a password, or in the format from before 2007")
}

/// Reads a template, or a file that is to be changed: then `keep_slides`
/// says that its slides stay, and they are looked at as closely as the
/// rest. Problems are reported under `/template`.
pub fn read(
    bytes: &[u8],
    limits: &PackageLimits,
    keep_slides: bool,
    wanted: Wanted,
    deadline: Option<std::time::Instant>,
) -> Result<Template, Problem> {
    let late = || deadline.is_some_and(|d| std::time::Instant::now() >= d);
    if let Some(what) = locked(bytes) {
        return Err(problem(what).hint(
            "hand it over opened: the command line takes --password-file, a library opens it with the crate office-lock",
        ));
    }
    let timed = PackageLimits {
        deadline: limits.deadline.or(deadline),
        ..limits.clone()
    };
    let mut package = Package::read(bytes, &timed).map_err(|e| {
        if e == kheru_ooxml::Error::Late {
            return too_late();
        }
        problem(format!(
            "the template is not a presentation that can be read: {e}"
        ))
        .hint("use a .pptx, .potx or .thmx file saved by PowerPoint")
    })?;
    open_design(&mut package, &timed, wanted)?;
    let presentation = package
        .targets_by_type(ROOT, ns::rel::OFFICE_DOCUMENT)
        .into_iter()
        .next()
        .ok_or_else(|| fail("presentation part"))?;
    let pres = xml(&package, &presentation, limits)?;
    if !pres.is(ns::P, "presentation") {
        return Err(problem("the template is not a PowerPoint file")
            .hint("use a .pptx, .potx or .thmx file"));
    }

    // Anything the file would fetch from elsewhere when opened is refused:
    // a presentation made from a template must not call out.
    let names: Vec<String> = package.names().map(str::to_owned).collect();
    for source in names.iter().map(String::as_str).chain([ROOT]) {
        if let Some(rels) = package.rels(source)
            && let Some(rel) = rels
                .iter()
                .find(|r| r.external && r.rel_type != ns::rel::HYPERLINK && !is_web_film(r))
        {
            let target: String = rel.target.chars().take(60).collect();
            return Err(problem(format!(
                "the template refers to a file outside itself (\"{target}\")"
            ))
            .hint("embed linked pictures and media in the template, then save it again"));
        }
    }

    let size = pres
        .child(ns::P, "sldSz")
        .and_then(|s| Some((pt(s, "cx")?, pt(s, "cy")?)))
        .filter(|(w, h)| (72.0..=4032.0).contains(w) && (72.0..=4032.0).contains(h))
        .map(|(width, height)| SlideSize { width, height })
        .ok_or_else(|| fail("usable slide size"))?;

    // Most files have one master. The first one is used unless a slide
    // names another.
    let master_ids: Vec<&str> = pres
        .child(ns::P, "sldMasterIdLst")
        .into_iter()
        .flat_map(|l| l.children_named(ns::P, "sldMasterId"))
        .filter_map(|m| m.attr_ns(ns::R, "id"))
        .collect();
    let mut masters: Vec<Design> = Vec::new();
    let mut unusable = Vec::new();
    let mut master_set = std::collections::HashSet::new();
    let mut layouts = 0;
    let letters = Letters::new(deadline);
    for (id, place) in master_ids.into_iter().zip(1..) {
        let Some(name) = package.target(&presentation, id) else {
            if masters.is_empty() {
                return Err(fail("slide master"));
            }
            unusable.push((place, "it is missing in the file".to_owned()));
            continue;
        };
        // Named twice, it is still one.
        if !master_set.insert(name.clone()) {
            continue;
        }
        // Something else in the list is no master that merely cannot be
        // used: the list would lead to it in the file that is written.
        let sound = package
            .get(&name)
            .is_some_and(|p| p.content_type.eq_ignore_ascii_case(CT_MASTER))
            && xml(&package, &name, limits)?.is(ns::P, "sldMaster");
        if !sound {
            return Err(problem(
                "the template is damaged: its list of masters names something that is not a master",
            )
            .hint("open the template in PowerPoint and save it again"));
        }
        if masters.len() >= MAX_MASTERS {
            unusable.push((place, format!("only {MAX_MASTERS} masters can be used")));
            continue;
        }
        let before = layouts;
        match master_design(&package, &name, size, limits, &mut layouts, &letters) {
            Ok(design) => masters.push(Design { place, ..design }.with_turned()),
            // The first one has to be sound. What is wrong with another
            // matters only to a slide that names it.
            Err(e) if masters.is_empty() || late() => return Err(e),
            Err(e) => {
                layouts = before;
                unusable.push((place, e.message));
            }
        }
    }
    let mut masters = masters.into_iter();
    let mut design = masters.next().ok_or_else(|| fail("slide master"))?;
    design.others = masters.collect();
    design.unusable = unusable;

    // The slides: each entry of the list has to be a slide of its own.
    let damaged = |what: String| {
        problem(format!("the template is damaged: {what}"))
            .hint("open the template in PowerPoint and save it again")
    };
    // A second list, wherever it stands, would name slides that go.
    let mut lists = 0;
    pres.walk(&mut |e| lists += usize::from(e.is(ns::P, "sldIdLst")));
    if lists > 1 {
        return Err(damaged("it has more than one list of slides".into()));
    }
    let mut slides: Vec<String> = Vec::new();
    let mut slide_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    for entry in pres
        .child(ns::P, "sldIdLst")
        .into_iter()
        .flat_map(|l| l.elements())
    {
        if slides.len() >= MAX_FILE_SLIDES {
            return Err(problem(format!(
                "the template has more than {MAX_FILE_SLIDES} slides"
            )));
        }
        let rel = entry
            .attr_ns(ns::R, "id")
            .and_then(|id| package.rels(&presentation)?.get(id))
            .filter(|r| r.rel_type == ns::rel::SLIDE && !r.external);
        let target = rel.and_then(|r| package.target(&presentation, &r.id));
        let is_slide = target.as_ref().is_some_and(|t| {
            package
                .get(t)
                .is_some_and(|p| p.content_type.eq_ignore_ascii_case(CT_SLIDE))
        });
        let Some(target) = target.filter(|_| is_slide) else {
            return Err(damaged(
                "its list of slides names something that is not a slide".into(),
            ));
        };
        if !slide_set.insert(target.clone()) {
            return Err(damaged("its list of slides names a slide twice".into()));
        }
        slides.push(target);
    }

    // What stays in the file has to hold together, and has to be plain
    // content: a part that points to one that is missing makes PowerPoint
    // offer a repair, and what runs or loads by itself is not carried into
    // a file Kheru writes. Slides that go are not looked at.
    let mut warnings = Vec::new();
    let mut links_out = 0usize;
    let mut svg_out = 0usize;
    let mut svg_seen: std::collections::HashMap<String, Option<String>> =
        std::collections::HashMap::new();
    let mut dropped: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    // Addresses that were taken out, and drawings in VML.
    let mut led_to: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut vml: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // Kinds of media that may say who made them and cannot be cleaned.
    let mut noted: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut todo = vec![ROOT.to_owned()];
    while let Some(source) = todo.pop() {
        if late() {
            return Err(too_late());
        }
        let rels: Vec<kheru_ooxml::opc::Relationship> = package
            .rels(&source)
            .map(|r| r.iter().cloned().collect())
            .unwrap_or_default();
        let mut drop_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut external: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut films: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut bad: std::collections::HashSet<&str> = std::collections::HashSet::new();
        // Pictures that hold more than a drawing, and what is wrong.
        let mut bad_svg: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
        for rel in &rels {
            if is_web_film(rel) {
                films.insert(&rel.id);
                continue;
            }
            if rel.external {
                // Only links are left; the rest was refused above.
                external.insert(&rel.id);
                if !safe_address(&rel.target) {
                    bad.insert(&rel.id);
                }
                continue;
            }
            let kind = || -> String {
                let tail = rel.rel_type.rsplit('/').next().unwrap_or("");
                tail.chars().take(60).collect()
            };
            match policy(&rel.rel_type) {
                Policy::Keep => {}
                Policy::Drop => {
                    drop_ids.insert(&rel.id);
                    dropped.insert(if rel.rel_type.contains("vbaProject") {
                        "macros"
                    } else if rel.rel_type.contains("digital-signature") {
                        "its signature"
                    } else {
                        "changes to the ribbon and panes of add-ins"
                    });
                    continue;
                }
                Policy::Refuse(what) => {
                    return Err(problem(format!("the template holds {what}"))
                        .hint("remove it in PowerPoint and save the template again"));
                }
                Policy::Unknown => {
                    return Err(problem(format!(
                        "the template holds a part of a kind Kheru does not know (\"{}\")",
                        kind()
                    ))
                    .hint("only what is known to be plain content is carried over; remove the part in PowerPoint and save the template again"));
                }
            }
            let slide_part = rel.rel_type == ns::rel::SLIDE || rel.rel_type == ns::rel::NOTES_SLIDE;
            if slide_part && !keep_slides {
                continue;
            }
            let Some(target) = package
                .target(&source, &rel.id)
                .filter(|t| package.contains(t))
            else {
                let target: String = rel.target.chars().take(60).collect();
                return Err(damaged(format!(
                    "a part points to \"{target}\", which is missing"
                )));
            };
            // Whatever the relationship is called: the part says what it is.
            let content = package
                .get(&target)
                .map(|p| p.content_type.to_ascii_lowercase())
                .unwrap_or_default();
            if content.contains("vbaproject") || content.contains("vbadata") {
                drop_ids.insert(&rel.id);
                dropped.insert("macros");
                continue;
            }
            if content.contains("activex") || content.contains("webextension") {
                return Err(problem(
                    "the template holds a control or an add-in that loads when the file is opened",
                )
                .hint("remove it in PowerPoint and save the template again"));
            }
            if rel.rel_type.ends_with("/vmlDrawing") || content.contains("vmldrawing") {
                vml.insert(target.clone());
            }
            // An SVG is a program's input of its own: it is looked at as
            // closely as one the caller hands over.
            if let Some(part) = package.get(&target)
                && is_svg(
                    &target,
                    &content,
                    rel.rel_type == ns::rel::IMAGE,
                    &part.data,
                )
            {
                let wrong = svg_seen.entry(target.clone()).or_insert_with(|| {
                    kheru_ooxml::svg::check(&part.data, MAX_SVG_BITMAP, limits)
                        .err()
                        .map(|e| e.to_string())
                });
                if let Some(wrong) = wrong {
                    bad_svg.insert(&rel.id, wrong.clone());
                    continue;
                }
            }
            if seen.insert(target.clone()) {
                todo.push(target);
            }
        }
        if !drop_ids.is_empty() {
            package
                .rels_mut(&source)
                .retain(|r| !drop_ids.contains(r.id.as_str()));
        }
        // Parts that are not XML have no links that could use an address, and
        // neither has the package itself.
        let is_xml = source != ROOT
            && package.get(&source).is_some_and(|p| {
                let kind = p.content_type.to_ascii_lowercase();
                kind.ends_with("xml")
            });
        if !is_xml && !bad.is_empty() {
            links_out += bad.len();
            led_to.extend(
                rels.iter()
                    .filter(|r| bad.contains(r.id.as_str()))
                    .map(|r| r.target.chars().take(60).collect::<String>()),
            );
            package
                .rels_mut(&source)
                .retain(|r| !bad.contains(r.id.as_str()));
        }
        if source == ROOT {
            continue;
        }
        // Subtitles are text, and nothing else may call itself that.
        let subtitles = package.get(&source).is_some_and(|p| {
            p.content_type.eq_ignore_ascii_case(ns::ct::SUBTITLES)
                && !kheru_ooxml::clip::is_boxed(&p.data)
        });
        if subtitles {
            let data = package.get(&source).map_or(&[][..], |p| &p.data);
            let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
            if !data.starts_with(b"WEBVTT") {
                let name: String = source.chars().take(120).collect();
                return Err(
                    problem(format!("{name} is no file of subtitles in WebVTT")).hint(
                        "take the subtitles out in PowerPoint, or insert them as WebVTT, and save the file again",
                    ),
                );
            }
        }
        // A player would load what a film points to from wherever it lies.
        if !subtitles
            && let Some(part) = package.get(&source)
            && may_play(&source, &part.content_type, &part.data)
            && let Err(e) = kheru_ooxml::clip::stays_here(&part.data)
        {
            let name: String = source.chars().take(120).collect();
            return Err(problem(format!("{name} cannot be carried over: {e}"))
                .hint("take the sound or film out in PowerPoint and save the file again"));
        }
        // What cameras and programs note in pictures of a template goes with
        // the names of those who made it. A file that is changed keeps it.
        if !keep_slides && let Some(part) = package.get_mut(&source) {
            let data = std::mem::take(&mut part.data);
            let (data, left) = without_notes(data, &source, &part.content_type, limits);
            part.data = data;
            noted.extend(left);
        }
        // Parts in XML are carried over as they are, so they have to be
        // well-formed at least, and may only use what they have.
        if !is_xml {
            continue;
        }
        let mut root = xml(&package, &source, limits)?;
        if !bad_svg.is_empty() {
            let gone = bad_svg.keys().copied().collect();
            let taken = strip_svg(&mut root, &gone, 0);
            svg_out += taken;
            // Whatever else uses it has no bitmap to show instead.
            let left: std::collections::HashSet<&str> = rels
                .iter()
                .map(|r| r.id.as_str())
                .filter(|id| !gone.contains(id))
                .collect();
            if let Some(id) = unknown_ref(&root, &left, 0)
                && let Some(wrong) = bad_svg.get(id)
            {
                return Err(problem(format!(
                    "a picture of the template cannot be carried over: {wrong}"
                ))
                .hint("replace the picture in PowerPoint and save the template again"));
            }
            package
                .rels_mut(&source)
                .retain(|r| !gone.contains(r.id.as_str()));
            if taken > 0 {
                let kind = package
                    .get(&source)
                    .map(|p| p.content_type.clone())
                    .unwrap_or_default();
                package
                    .put_xml(&source, &kind, root.to_document())
                    .map_err(|e| problem(format!("the template cannot be read: {e}")))?;
            }
        }
        let ids: std::collections::HashSet<&str> = rels
            .iter()
            .map(|r| r.id.as_str())
            .filter(|id| !drop_ids.contains(id) && !bad_svg.contains_key(id))
            .collect();
        if let Some(id) = unknown_ref(&root, &ids, 0) {
            let id: String = id.chars().take(40).collect();
            let source: String = source.chars().take(120).collect();
            return Err(damaged(format!(
                "{source} uses the relationship \"{id}\", which it does not have"
            )));
        }
        if let Some(id) = loads_from_outside(&root, &external, &films, 0) {
            let target: String = rels
                .iter()
                .find(|r| r.id == id)
                .map(|r| r.target.chars().take(60).collect())
                .unwrap_or_default();
            return Err(problem(format!(
                "the template refers to a file outside itself (\"{target}\")"
            ))
            .hint("embed linked pictures and media in the template, then save it again"));
        }
        // An address no link uses goes as well, and is told like the others.
        let mut unused = bad.clone();
        let taken = strip_unsafe_links(&mut root, &bad, &mut unused, 0);
        if taken > 0 || !bad.is_empty() {
            links_out += taken + unused.len();
            for rel in rels.iter().filter(|r| bad.contains(r.id.as_str())) {
                led_to.insert(rel.target.chars().take(60).collect());
            }
            package
                .rels_mut(&source)
                .retain(|r| !bad.contains(r.id.as_str()));
            if taken > 0 {
                let kind = package
                    .get(&source)
                    .map(|p| p.content_type.clone())
                    .unwrap_or_default();
                package
                    .put_xml(&source, &kind, root.to_document())
                    .map_err(|e| problem(format!("the template cannot be read: {e}")))?;
            }
        }
    }
    // A drawing in VML names addresses in ways of its own.
    for name in &vml {
        if late() {
            return Err(too_late());
        }
        let rels: Vec<kheru_ooxml::opc::Relationship> = package
            .rels(name)
            .map(|r| r.iter().cloned().collect())
            .unwrap_or_default();
        // Addresses that are not allowed are gone already.
        let ids = |external: bool| {
            rels.iter()
                .filter(move |r| r.external == external)
                .map(|r| r.id.as_str())
                .collect::<std::collections::HashSet<&str>>()
        };
        let (own, safe) = (ids(false), ids(true));
        let mut root = xml(&package, name, limits)
            .map_err(|p| p.hint("open the file in PowerPoint and save it again"))?;
        let mut used = std::collections::HashSet::new();
        let mut taken: Vec<String> = Vec::new();
        let changed = close_vml(&mut root, &own, &safe, &mut used, &mut taken, 0);
        // What nothing clicks on could only be loaded.
        let gone = |r: &kheru_ooxml::opc::Relationship| r.external && !used.contains(&r.id);
        taken.extend(
            rels.iter()
                .filter(|r| gone(r))
                .map(|r| r.target.chars().take(60).collect::<String>()),
        );
        if !taken.is_empty() {
            links_out += taken.len();
            led_to.extend(taken);
            package.rels_mut(name).retain(|r| !gone(r));
        }
        if changed {
            let kind = package
                .get(name)
                .map(|p| p.content_type.clone())
                .unwrap_or_default();
            package
                .put_xml(name, &kind, root.to_document())
                .map_err(|e| problem(format!("the template cannot be read: {e}")))?;
        }
    }
    if svg_out > 0 {
        warnings.push(
            problem(format!(
                "{svg_out} SVG picture(s) of the template hold more than a drawing; their bitmaps are shown instead"
            ))
            .hint("save those pictures as plain SVG if they should stay sharp at every size"),
        );
    }
    if links_out > 0 {
        let to = if led_to.is_empty() {
            String::new()
        } else {
            let to: Vec<String> = led_to.iter().take(3).map(|t| format!("\"{t}\"")).collect();
            let more = if led_to.len() > 3 { " and others" } else { "" };
            format!(" ({}{more})", to.join(", "))
        };
        warnings.push(
            problem(format!(
                "{links_out} link(s) of the template were taken out: they led to a file, started a program, loaded a picture or held a web page{to}"
            ))
            .hint("links to https, http, mailto and tel addresses and to slides stay"),
        );
    }
    if !noted.is_empty() {
        let what: Vec<&str> = noted.into_iter().collect();
        warnings.push(
            problem(format!(
                "the template holds media that may say who made them, where and when; that is not taken out of: {}",
                what.join(", ")
            ))
            .hint("save them as PNG, MP4 or MP3 if that matters"),
        );
    }
    if !dropped.is_empty() {
        let what: Vec<&str> = dropped.into_iter().collect();
        warnings.push(problem(format!(
            "left out of the template: {}",
            what.join(", ")
        )));
    }
    Ok(Template {
        design,
        package,
        presentation,
        came: slides.len(),
        slides,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the crate that opens them, encrypted files are still told of.
    #[cfg(not(feature = "password"))]
    #[test]
    fn an_encrypted_file_is_told_without_the_crate_for_it() {
        let file = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
        assert!(super::locked(&file).is_some_and(|m| m.contains("password")));
        assert!(super::locked(b"PK").is_none());
    }

    #[test]
    fn a_layout_for_a_statement_is_told_from_one_for_financial_statements() {
        let title = PhDef {
            ph: Ph {
                kind: PhKind::Title,
                idx: 0,
                bare: false,
            },
            name: String::new(),
            frame: Rect::new(0.0, 0.0, 1.0, 1.0),
            levels: Vec::new(),
            anchor: VAlign::Top,
            insets: [0.0; 4],
            fill: None,
        };
        let of = |kind: Option<&str>, name: &str| purpose(kind, name, std::slice::from_ref(&title));
        for name in [
            "Statement",
            "1_Statement",
            "Big statement",
            "Kernaussage",
            "Key message 2",
        ] {
            assert_eq!(of(None, name), Layout::Statement, "{name}");
        }
        for name in [
            "Financial statement",
            "Income Statement",
            "Mission statements",
        ] {
            assert_ne!(of(None, name), Layout::Statement, "{name}");
        }
        assert_eq!(of(Some("tbl"), "Statement"), Layout::Table);
    }
}
