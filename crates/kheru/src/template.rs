//! Reads the design of an existing presentation or template: its size,
//! theme, text styles and layouts with their placeholders.
//!
//! The file itself is kept and written out again with new slides, so that
//! everything in it that Kheru does not understand (pictures on the master,
//! effects, embedded fonts) stays as it is. What is read here is only what
//! is needed to place content and to measure text.

use kheru_ooxml::color::{Color, SchemeColor, contrast, luminance};
use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::theme::Theme;
use kheru_ooxml::xml::Element;
use kheru_ooxml::{Limits as PackageLimits, ns};

use crate::decode::Problem;
use crate::design::{Design, LayoutDef, PhDef, Tokens};
use crate::model::{Align, Layout, SlideSize, VAlign};
use crate::scene::{Ph, PhKind, Rect};
use crate::text::{CharStyle, FontRef, LevelStyle, Marker, ParaStyle};

/// The most layouts read from a template.
pub const MAX_LAYOUTS: usize = 200;

const EMU_PER_PT: f64 = 12_700.0;

fn problem(message: impl Into<String>) -> Problem {
    Problem::new("/template", message)
}

fn pt(el: &Element, name: &str) -> Option<f64> {
    let v: f64 = el.attr(name)?.trim().parse().ok()?;
    v.is_finite().then_some(v / EMU_PER_PT)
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
        if let Some(sz) = run.attr("sz").and_then(|v| v.parse::<f64>().ok()) {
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
        if let Some(spc) = run.attr("spc").and_then(|v| v.parse::<f64>().ok()) {
            chars.tracking = (spc / 100.0).clamp(-100.0, 100.0);
        }
        if let Some(color) = run.child(ns::A, "solidFill").and_then(Color::parse_child) {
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
            let v: f64 = p.attr("val")?.parse().ok()?;
            return Some((v / 100.0).clamp(0.0, 1000.0));
        }
        let p = el.child(ns::A, "spcPct")?;
        let v: f64 = p.attr("val")?.trim_end_matches('%').parse().ok()?;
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
                    .and_then(|v| v.trim_end_matches('%').parse::<f64>().ok())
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
    list: Option<Element>,
}

fn raw_placeholders(root: &Element) -> Vec<RawPh> {
    let mut out = Vec::new();
    let Some(tree) = root.path(ns::P, &["cSld", "spTree"]) else {
        return out;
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
        out.push(RawPh {
            kind,
            bare,
            idx,
            name,
            frame,
            insets: [inset("lIns"), inset("tIns"), inset("rIns"), inset("bIns")],
            anchor,
            list: body.and_then(|b| b.child(ns::A, "lstStyle")).cloned(),
        });
    }
    out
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
}

/// Reads a template. Problems are reported under `/template`.
pub fn read(bytes: &[u8], limits: &PackageLimits) -> Result<Template, Problem> {
    let package = Package::read(bytes, limits).map_err(|e| {
        problem(format!(
            "the template is not a presentation that can be read: {e}"
        ))
        .hint("use a .pptx or .potx file saved by PowerPoint")
    })?;
    let fail = |what: &str| problem(format!("the template has no {what}"));
    let presentation = package
        .targets_by_type(ROOT, ns::rel::OFFICE_DOCUMENT)
        .into_iter()
        .next()
        .ok_or_else(|| fail("presentation part"))?;
    let xml = |name: &str| {
        package
            .xml(name, limits)
            .map_err(|e| problem(format!("{name} cannot be read: {e}")))
    };
    let pres = xml(&presentation)?;
    if !pres.is(ns::P, "presentation") {
        return Err(
            problem("the template is not a PowerPoint file").hint("use a .pptx or .potx file")
        );
    }

    // Anything the file would fetch from elsewhere when opened is refused:
    // a presentation made from a template must not call out.
    let names: Vec<String> = package.names().map(str::to_owned).collect();
    for source in names.iter().map(String::as_str).chain([ROOT]) {
        if let Some(rels) = package.rels(source)
            && let Some(rel) = rels
                .iter()
                .find(|r| r.external && r.rel_type != ns::rel::HYPERLINK)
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

    let master_id = pres
        .path(ns::P, &["sldMasterIdLst", "sldMasterId"])
        .and_then(|m| m.attr_ns(ns::R, "id"))
        .ok_or_else(|| fail("slide master"))?;
    let master_name = package
        .target(&presentation, master_id)
        .ok_or_else(|| fail("slide master"))?;
    let master_xml = xml(&master_name)?;
    let theme_name = package
        .targets_by_type(&master_name, ns::rel::THEME)
        .into_iter()
        .next()
        .ok_or_else(|| fail("theme"))?;
    let theme_part = package.get(&theme_name).ok_or_else(|| fail("theme"))?;
    let theme = Theme::parse(&theme_part.data, limits)
        .map_err(|e| problem(format!("the theme cannot be read: {e}")))?;

    // The colour map of the master says which theme colours are text and
    // which background.
    let mut color_map = Vec::new();
    if let Some(map) = master_xml.child(ns::P, "clrMap") {
        for (slot, name) in [
            (SchemeColor::Bg1, "bg1"),
            (SchemeColor::Tx1, "tx1"),
            (SchemeColor::Bg2, "bg2"),
            (SchemeColor::Tx2, "tx2"),
        ] {
            if let Some(to) = map.attr(name).and_then(SchemeColor::from_name) {
                color_map.push((slot, to));
            }
        }
    }

    let styles = master_xml.child(ns::P, "txStyles");
    let levels_of = |name: &str| {
        let mut levels = vec![start_level(); 9];
        apply_levels(styles.and_then(|s| s.child(ns::P, name)), &mut levels);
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
        placeholders: raw_placeholders(&master_xml),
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
    if layout_ids.len() > MAX_LAYOUTS {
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
                    list: None,
                }),
            size,
        ),
        other: master.other[0].clone(),
        footers: master
            .placeholders
            .iter()
            .filter(|p| matches!(p.kind, PhKind::Date | PhKind::Footer | PhKind::SlideNumber))
            .map(|p| master.resolve(p, size))
            .collect(),
        layouts: Vec::new(),
        tokens: Tokens {
            margin: 54.0,
            gap: 24.0,
            radius: 8.0,
            scale: 1.0,
        },
        panel: Color::scheme(SchemeColor::Accent(1)),
        on_panel: Color::rgb(255, 255, 255),
        color_map,
        theme,
    };
    let back = design.rgb(&master_bg);
    design.dark = luminance(back) < 0.2;
    let accent = design.rgb(&design.panel);
    let text = design.slot(SchemeColor::Tx1);
    if contrast([255, 255, 255], accent) < contrast(text, accent) {
        design.on_panel = Color::scheme(SchemeColor::Tx1);
    }
    // Measures follow the template: its margins and the size of its slides.
    let scale = (size.height / 540.0)
        .min(size.width / 960.0 * 1.25)
        .clamp(0.4, 3.0);
    design.tokens = Tokens {
        margin: design
            .body
            .frame
            .x
            .clamp(size.width * 0.02, size.width * 0.15),
        gap: 24.0 * scale,
        radius: 8.0 * scale,
        scale,
    };

    for id in layout_ids {
        let Some(name) = package.target(&master_name, id) else {
            continue;
        };
        let root = xml(&name)?;
        if !root.is(ns::P, "sldLayout") {
            continue;
        }
        let raw = raw_placeholders(&root);
        let placeholders: Vec<PhDef> = raw.iter().map(|p| master.resolve(p, size)).collect();
        let title = root
            .child(ns::P, "cSld")
            .and_then(|c| c.attr("name"))
            .unwrap_or("Layout")
            .chars()
            .take(120)
            .collect::<String>();
        let bg = background(&root);
        let on = design.rgb(&bg.unwrap_or(master_bg));
        let ink = placeholders
            .iter()
            .find(|p| p.ph.kind == PhKind::Body)
            .or(placeholders.first())
            .map_or(Color::scheme(SchemeColor::Tx1), |p| p.level(0).chars.color);
        // If the layout's own text colour does not read on its background
        // (a picture may lie between them), free text takes black or white.
        let ink = if contrast(design.rgb(&ink), on) >= 3.0 {
            ink
        } else if luminance(on) < 0.3 {
            Color::rgb(255, 255, 255)
        } else {
            Color::rgb(17, 24, 39)
        };
        design.layouts.push(LayoutDef {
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
        });
    }
    if design.layouts.is_empty() {
        return Err(fail("layouts"));
    }

    let slides = pres
        .child(ns::P, "sldIdLst")
        .map(|l| {
            l.elements()
                .filter_map(|e| e.attr_ns(ns::R, "id"))
                .filter_map(|id| package.target(&presentation, id))
                .collect()
        })
        .unwrap_or_default();
    // What stays in the file has to hold together: a part that points to
    // one that is missing makes PowerPoint offer a repair. The slides go, so
    // they are not looked at.
    let slides: Vec<String> = slides;
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![ROOT.to_owned()];
    while let Some(source) = todo.pop() {
        let Some(rels) = package.rels(&source) else {
            continue;
        };
        for rel in rels.iter().filter(|r| !r.external) {
            if rel.rel_type == ns::rel::SLIDE || rel.rel_type == ns::rel::NOTES_SLIDE {
                continue;
            }
            match package.target(&source, &rel.id) {
                Some(target) if package.contains(&target) => {
                    if !slides.contains(&target) && seen.insert(target.clone()) {
                        // Parts in XML are carried over as they are, so
                        // they have to be well-formed at least.
                        let is_xml = package
                            .get(&target)
                            .is_some_and(|p| p.content_type.ends_with("xml"));
                        if is_xml {
                            let root = xml(&target)?;
                            let ids: std::collections::HashSet<&str> = package
                                .rels(&target)
                                .into_iter()
                                .flat_map(|r| r.iter())
                                .map(|r| r.id.as_str())
                                .collect();
                            if let Some(id) = unknown_ref(&root, &ids, 0) {
                                let id: String = id.chars().take(40).collect();
                                return Err(problem(format!(
                                    "the template is damaged: {target} uses the relationship \"{id}\", which it does not have"
                                ))
                                .hint("open the template in PowerPoint and save it again"));
                            }
                        }
                        todo.push(target);
                    }
                }
                _ => {
                    let target: String = rel.target.chars().take(60).collect();
                    return Err(problem(format!(
                        "the template is damaged: a part points to \"{target}\", which is missing"
                    ))
                    .hint("open the template in PowerPoint and save it again"));
                }
            }
        }
    }
    Ok(Template {
        design,
        package,
        presentation,
        slides,
    })
}
