//! A slide: what the master, the layout and the slide itself put on it, in
//! that order.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use kheru_ooxml::ns::{self, rel};
use kheru_ooxml::theme::Theme;
use kheru_ooxml::{Element, Package};

use crate::Limits;
use crate::behind::{Mark, MarkKind};
use crate::canvas::{Canvas, Matrix, Outline, Paint, Rgba, Step};
use crate::custom;
use crate::fonts;
use crate::math;
use crate::pixels::Pixels;
use crate::preset::{self, Part};
use crate::solid::Solid;
use crate::style::{Effects, EndKind, Fill, Line, Look, fill_of, length, number, share, yes};
use crate::text::{self, Align, Anchor, Face, OBJECT, Para, Space, Span};

/// The longer side of an SVG of the file when it is drawn, in pixels.
const SVG_SIDE: usize = 2000;
/// How deep groups may lie in each other.
const MAX_DEPTH: usize = 32;
/// The most steps of the outlines of all formulas of a slide.
const MAX_FORMULAS: usize = 2_000_000;

/// A presentation that was read.
pub struct Deck<'a> {
    pub package: &'a Package,
    pub limits: &'a Limits,
    pub slides: Vec<String>,
    /// The size of the slides in points.
    pub size: (f64, f64),
    root: Element,
    table_styles: Option<Element>,
    parts: std::cell::RefCell<HashMap<String, Rc<Element>>>,
    pictures: std::cell::RefCell<Pictures>,
    /// The mean colours of pictures that fill letters, and how many pixels
    /// may still be looked at for them.
    letters: std::cell::RefCell<HashMap<String, Option<[u8; 3]>>>,
    letter_pixels: std::cell::Cell<u64>,
    pub deadline: std::cell::Cell<Instant>,
}

#[derive(Default)]
struct Pictures {
    /// Pictures that were read, or why they cannot be shown.
    known: HashMap<String, Result<Rc<Pixels>, &'static str>>,
    /// How many pixels are kept.
    kept: u64,
}

/// Where a shape lies, and how its neighbours in a group are placed.
#[derive(Clone, Copy)]
struct Space2 {
    m: Matrix,
    scale: (f64, f64),
    shift: (f64, f64),
}

#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    turn: f64,
    flip_h: bool,
    flip_v: bool,
}

/// The part a shape is in: whose relationships it uses.
#[derive(Clone, Copy)]
struct Source<'a> {
    part: &'a str,
    group_fill: Option<&'a GroupFill>,
    /// Whether this is the drawing of a diagram: there is no other in it.
    drawing: bool,
}

/// The fill a group gives, its frame, and where that lies.
#[derive(Clone)]
struct GroupFill {
    fill: Fill,
    frame: Frame,
    m: Matrix,
}

/// The most shapes of a layout that are remembered.
const MAX_MARKS: usize = 200;

/// Remembers where the shapes of a layout left something to see.
#[derive(Default)]
struct Watch {
    marks: Vec<Mark>,
    /// The canvas before the text of the shape at hand was drawn.
    before_text: Option<Vec<u8>>,
    /// Whether something in the shape at hand could not be drawn.
    missing: bool,
}

/// What is drawn of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Only {
    Body,
    Words,
}

/// How a shape and its words stand in space.
#[derive(Debug, Clone, PartialEq, Default)]
struct Stand {
    body: Option<Solid>,
    words: Option<Solid>,
}

/// Everything one slide is drawn with.
pub struct Page<'d, 'a> {
    pub deck: &'d Deck<'a>,
    pub canvas: Canvas,
    pub look: Look,
    /// From points to pixels.
    pub zoom: Matrix,
    /// The background, and the part it is in: shapes may be filled with it.
    ground: Option<(Fill, String)>,
    /// The part the theme is in.
    theme: String,
    number: usize,
    layout: Option<Rc<Element>>,
    master: Option<Rc<Element>>,
    shapes: usize,
    /// What is remembered about the shapes, if anybody asked for it.
    watch: Option<Watch>,
    /// Whether something is being drawn by itself, to be laid over the rest.
    /// What is inside it is not taken apart once more, which would double
    /// the work with every level.
    layered: bool,
    /// Whether text is left out, as in the shadow of a table.
    wordless: bool,
    /// Whether only the words of a shape are drawn, or only what is not
    /// words, because it stands in space.
    only: Option<Only>,
    /// The marks of a series of a chart that has effects, kept until it is
    /// complete.
    pub marks: Option<Vec<Drawn>>,
    /// How the group around is turned in space, and its middle.
    camera: Option<(Solid, (f64, f64))>,
    /// Whether the line at hand is drawn without its effects, which are
    /// made of all of it, with its ends.
    bare: bool,
    /// How many steps the outlines of formulas may still have.
    formulas: std::cell::Cell<usize>,
}

impl<'a> Deck<'a> {
    pub fn new(package: &'a Package, limits: &'a Limits) -> Result<Self, String> {
        let main = package
            .targets_by_type(kheru_ooxml::opc::ROOT, rel::OFFICE_DOCUMENT)
            .into_iter()
            .next()
            .ok_or("the file has no main part")?;
        let read = |name: &str| {
            package
                .xml(name, &limits.package)
                .map_err(|e| e.to_string())
        };
        let root = read(&main)?;
        if !root.is(ns::P, "presentation") {
            return Err("the file is not a presentation".into());
        }
        let size = root.child(ns::P, "sldSz");
        let side = |n: &str, usual: f64| {
            size.and_then(|s| length(s, n))
                .unwrap_or(usual)
                .clamp(36.0, 4032.0)
        };
        let slides = root
            .child(ns::P, "sldIdLst")
            .into_iter()
            .flat_map(Element::elements)
            .filter_map(|s| package.target(&main, s.attr_ns(ns::R, "id")?))
            .collect();
        let table_styles = package
            .targets_by_type(&main, rel::TABLE_STYLES)
            .first()
            .and_then(|n| read(n).ok());
        Ok(Self {
            size: (side("cx", 960.0), side("cy", 540.0)),
            package,
            limits,
            slides,
            root,
            table_styles,
            parts: Default::default(),
            pictures: Default::default(),
            letters: Default::default(),
            letter_pixels: std::cell::Cell::new(crate::MAX_LETTER_PIXELS),
            deadline: std::cell::Cell::new(Instant::now() + limits.max_time),
        })
    }

    /// A part, read once.
    pub fn part(&self, name: &str) -> Result<Rc<Element>, String> {
        if let Some(p) = self.parts.borrow().get(name) {
            return Ok(p.clone());
        }
        let mut read = self
            .package
            .xml(name, &self.limits.package)
            .map_err(|e| format!("{name}: {e}"))?;
        // Letters are drawn in one colour. Only here it is known whose ids
        // the pictures have.
        crate::plain_letters(&mut read, &mut |id| {
            let picture = self.package.target(name, id)?;
            if let Some(known) = self.letters.borrow().get(&picture) {
                return *known;
            }
            let color = self.letter_color(&picture);
            self.letters.borrow_mut().insert(picture, color);
            color
        });
        let read = Rc::new(read);
        self.parts
            .borrow_mut()
            .insert(name.to_owned(), read.clone());
        Ok(read)
    }

    /// The mean colour of a picture that fills letters.
    fn letter_color(&self, name: &str) -> Option<[u8; 3]> {
        let data = &self.package.get(name)?.data;
        let info = kheru_ooxml::image::sniff(data, u32::MAX, &self.limits.package).ok()?;
        let pixels = u64::from(info.width) * u64::from(info.height);
        let left = self.letter_pixels.get().checked_sub(pixels)?;
        if Instant::now() >= self.deadline.get() {
            return None;
        }
        self.letter_pixels.set(left);
        crate::mean(data, &info)
    }

    /// Forgets the parts of a slide that is drawn.
    pub fn forget(&self, name: &str) {
        self.parts.borrow_mut().remove(name);
    }

    /// A picture of the file, made smaller if it is much larger than the
    /// `shown` pixels it can appear on, or why it cannot be shown.
    fn picture(&self, name: &str, shown: u64) -> Result<Rc<Pixels>, &'static str> {
        let mut all = self.pictures.borrow_mut();
        if let Some(p) = all.known.get(name) {
            return p.clone();
        }
        let read = || -> Result<Pixels, &'static str> {
            let data = &self.package.get(name).ok_or("it is not in the file")?.data;
            let kind = "its kind cannot be drawn here, or it is damaged";
            if crate::metafile::is_one(data) {
                return self.metafile(data).map_err(|_| kind);
            }
            if crate::ink::is_one(data) {
                let root = kheru_ooxml::xml::parse(data, &self.limits.package).map_err(|_| kind)?;
                return crate::ink::read(&root)
                    .and_then(|ink| self.own_svg(&ink.svg))
                    .map_err(|_| kind);
            }
            let info = kheru_ooxml::image::sniff(data, u32::MAX, &self.limits.package)
                .map_err(|_| kind)?;
            if info.format == kheru_ooxml::image::Format::Svg {
                let drawn = crate::svg::draw(
                    data,
                    SVG_SIDE,
                    self.limits.max_side,
                    &self.limits.package,
                    Some(self.deadline.get()),
                );
                let drawn = drawn.map_err(|_| kind)?;
                let mut pixels = drawn.pixels;
                pixels.notes = drawn.notes;
                return Ok(pixels);
            }
            let count = u64::from(info.width) * u64::from(info.height);
            if info.width.max(info.height) > self.limits.max_side
                || count > crate::pixels::MAX_PIXELS
            {
                return Err("it has too many pixels");
            }
            let mut pixels = Pixels::read(data, &info).map_err(|_| kind)?;
            let most = (shown * 4).max(4_000_000);
            while (pixels.width * pixels.height) as u64 > most {
                pixels = pixels.halved();
            }
            Ok(pixels)
        };
        let found = read().map(Rc::new);
        if let Ok(p) = &found {
            // Smaller ones may be made of it, a third of it together.
            let size = (p.width * p.height) as u64 * 4 / 3;
            if all.kept + size > self.limits.max_pixels_kept {
                // Those that were read before are read again if need be.
                all.known.retain(|_, p| p.is_err());
                all.kept = 0;
            }
            all.kept += size;
        }
        all.known.insert(name.to_owned(), found.clone());
        found
    }

    /// A metafile of Windows, drawn by way of an SVG.
    fn metafile(&self, data: &[u8]) -> Result<Pixels, String> {
        let drawing = crate::metafile::to_svg(data)?;
        let mut pixels = self.own_svg(&drawing.svg)?;
        pixels.notes = drawing.notes.into_iter().chain(pixels.notes).collect();
        Ok(pixels)
    }

    /// An SVG that was made here.
    fn own_svg(&self, svg: &str) -> Result<Pixels, String> {
        let mut limits = self.limits.package.clone();
        // It may be longer than a part of a file.
        limits.max_xml_bytes = limits.max_xml_bytes.max(svg.len() as u64);
        let drawn = crate::svg::draw(
            svg.as_bytes(),
            SVG_SIDE,
            u32::MAX,
            &limits,
            Some(self.deadline.get()),
        )?;
        let mut pixels = drawn.pixels;
        pixels.notes = drawn.notes;
        Ok(pixels)
    }

    pub fn late(&self) -> bool {
        Instant::now() > self.deadline.get()
    }
}

/// The properties of a shape: `p:spPr`, or `p:grpSpPr` of a group.
fn properties(el: &Element) -> Option<&Element> {
    el.elements()
        .find(|e| matches!(e.local(), "spPr" | "grpSpPr"))
}

fn frame_of(xfrm: &Element) -> Frame {
    let (off, ext) = (xfrm.child(ns::A, "off"), xfrm.child(ns::A, "ext"));
    let of = |e: Option<&Element>, n: &str| e.and_then(|e| length(e, n)).unwrap_or(0.0);
    Frame {
        x: of(off, "x"),
        y: of(off, "y"),
        w: of(ext, "cx").max(0.0),
        h: of(ext, "cy").max(0.0),
        turn: number(xfrm, "rot").unwrap_or(0.0) / 60_000.0,
        flip_h: yes(xfrm, "flipH").unwrap_or(false),
        flip_v: yes(xfrm, "flipV").unwrap_or(false),
    }
}

/// The placeholder a shape is, if it is one.
fn placeholder(el: &Element) -> Option<&Element> {
    el.elements()
        .find(|e| e.local().starts_with("nv"))?
        .child(ns::P, "nvPr")?
        .child(ns::P, "ph")
}

/// The name of a shape.
fn called(el: &Element) -> &str {
    el.elements()
        .find(|e| e.local().starts_with("nv"))
        .and_then(|n| n.child(ns::P, "cNvPr"))
        .and_then(|c| c.attr("name"))
        .unwrap_or("")
}

fn is_hidden(el: &Element) -> bool {
    el.elements()
        .find(|e| e.local().starts_with("nv"))
        .and_then(|n| n.child(ns::P, "cNvPr"))
        .is_some_and(|c| yes(c, "hidden") == Some(true))
}

/// The group a kind of placeholder belongs to on the master.
fn family(kind: &str) -> &str {
    match kind {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" => kind,
        _ => "body",
    }
}

/// Finds the placeholder a shape takes its place and style from.
fn matching<'e>(tree: &'e Element, ph: &Element, by_index: bool) -> Option<&'e Element> {
    let kind = ph.attr("type").unwrap_or("obj");
    let index = ph.attr("idx").unwrap_or("0");
    let all = || tree.elements().filter_map(|s| Some((s, placeholder(s)?)));
    let same_index = all()
        .find(|(_, p)| by_index && p.attr("idx").unwrap_or("0") == index && index != "0")
        .map(|(s, _)| s);
    let same_kind = || {
        all()
            .find(|(_, p)| p.attr("type").unwrap_or("obj") == kind)
            .map(|(s, _)| s)
    };
    let same_family = || {
        all()
            .find(|(_, p)| family(p.attr("type").unwrap_or("obj")) == family(kind))
            .map(|(s, _)| s)
    };
    same_index.or_else(same_kind).or_else(same_family)
}

fn tree(part: &Element) -> Option<&Element> {
    part.path(ns::P, &["cSld", "spTree"])
}

/// What paragraphs take their style from, the nearest first.
#[derive(Default)]
struct Styles<'e> {
    /// List styles of the shape and its placeholders.
    own: Vec<&'e Element>,
    /// The colour the style of the shape gives, and the typeface.
    color: Option<Rgba>,
    face: Option<&'e str>,
    bold: Option<bool>,
    italic: Option<bool>,
    /// The usual styles of the presentation.
    usual: Vec<&'e Element>,
    /// What an automatic fit makes of sizes and line spacing.
    scale: f64,
    less: f64,
    /// The part the text is in, whose pictures mark its lists.
    part: &'e str,
}

const LEVELS: [&str; 9] = [
    "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr",
    "lvl9pPr",
];

impl<'d, 'a> Page<'d, 'a> {
    /// Draws a slide, counted from 0, at a width in pixels.
    pub fn draw(deck: &'d Deck<'a>, index: usize, width: usize) -> Result<Self, String> {
        let name = deck.slides.get(index).ok_or("there is no such slide")?;
        let slide = deck.part(name)?;
        let layout_name = deck
            .package
            .targets_by_type(name, rel::SLIDE_LAYOUT)
            .into_iter()
            .next()
            .unwrap_or_default();
        let page = Self::start(
            deck,
            Some((&slide, name.as_str())),
            &layout_name,
            None,
            index,
            width,
        )?;
        deck.forget(name);
        Ok(page)
    }

    /// Draws what a layout puts behind every slide, on its own background
    /// or on a colour instead, and says where its pictures and words are.
    pub fn behind(
        deck: &'d Deck<'a>,
        layout: &str,
        color: Option<[u8; 3]>,
        map: Option<&Element>,
        width: usize,
    ) -> Result<(Self, Vec<Mark>), String> {
        deck.part(layout)?;
        let mut page = Self::start(deck, None, layout, Some((color, map)), 0, width)?;
        let marks = page.watch.take().map(|w| w.marks).unwrap_or_default();
        Ok((page, marks))
    }

    /// Draws a slide, or its layout alone. `only` says the latter, and
    /// which colour is behind it instead of its own background, and what its
    /// colours mean instead.
    fn start(
        deck: &'d Deck<'a>,
        own: Option<(&Rc<Element>, &str)>,
        layout_name: &str,
        only: Option<(Option<[u8; 3]>, Option<&Element>)>,
        index: usize,
        width: usize,
    ) -> Result<Self, String> {
        let (slide, name) = (own.map(|o| o.0), own.map_or("", |o| o.1));
        let next = |from: &str, kind: &str| {
            deck.package
                .targets_by_type(from, kind)
                .into_iter()
                .next()
                .unwrap_or_default()
        };
        let master_name = next(layout_name, rel::SLIDE_MASTER);
        let theme_name = next(&master_name, rel::THEME);
        let (layout, master) = (deck.part(layout_name).ok(), deck.part(&master_name).ok());
        let theme = deck.part(&theme_name)?;
        let own_map = |p: &'_ Rc<Element>| {
            p.path(ns::P, &["clrMapOvr"])
                .and_then(|m| m.child(ns::A, "overrideClrMapping"))
                .cloned()
        };
        let maps = [
            (slide.and_then(own_map)).or_else(|| only.and_then(|o| o.1.cloned())),
            layout.as_ref().and_then(own_map),
            master
                .as_ref()
                .and_then(|m| m.child(ns::P, "clrMap"))
                .cloned(),
        ];
        let maps: Vec<Option<&Element>> = maps.iter().map(Option::as_ref).collect();
        let look = Look::new(
            Theme::from_element(&theme).map_err(|e| e.to_string())?,
            (*theme).clone(),
            &maps,
        );
        let scale = width as f64 / deck.size.0;
        let height = ((deck.size.1 * scale).round() as usize).max(1);
        let mut page = Self {
            deck,
            canvas: Canvas::new(width, height),
            look,
            zoom: Matrix::scale(scale, height as f64 / deck.size.1),
            number: index
                + number(&deck.root, "firstSlideNum")
                    .filter(|n| (0.0..=1.0e6).contains(n))
                    .map_or(1, |n| n as usize),
            ground: None,
            theme: theme_name,
            layout: layout.clone(),
            master: master.clone(),
            shapes: 0,
            watch: only.is_some().then(Watch::default),
            layered: false,
            wordless: false,
            only: None,
            marks: None,
            camera: None,
            bare: false,
            formulas: std::cell::Cell::new(MAX_FORMULAS),
        };
        page.canvas.deadline = Some(deck.deadline.get());
        // The background: that of the slide, or of what is behind it.
        let sources = [
            (slide, name),
            (layout.as_ref(), layout_name),
            (master.as_ref(), master_name.as_str()),
        ];
        let plain = only.and_then(|o| o.0);
        if let Some([r, g, b]) = plain {
            for p in page.canvas.data.as_chunks_mut::<4>().0 {
                *p = [r, g, b, 255];
            }
            page.ground = Some((Fill::Solid([r, g, b, 255]), String::new()));
        }
        for (part, at) in sources {
            if plain.is_some() {
                break;
            }
            if let Some(bg) = part.and_then(|p| p.path(ns::P, &["cSld", "bg"])) {
                page.watched(None, "", |page| page.background(bg, at));
                break;
            }
        }
        let shows =
            |p: Option<&Rc<Element>>| p.and_then(|p| yes(p, "showMasterSp")).unwrap_or(true);
        let all = Space2 {
            m: Matrix::ONE,
            scale: (1.0, 1.0),
            shift: (0.0, 0.0),
        };
        if shows(slide) {
            if shows(layout.as_ref())
                && let Some(t) = master.as_ref().and_then(|m| tree(m))
            {
                page.tree(t, &master_name, all, true);
            }
            if let Some(t) = layout.as_ref().and_then(|l| tree(l)) {
                page.tree(t, layout_name, all, true);
            }
        }
        if let Some(t) = slide.and_then(|s| tree(s)) {
            page.tree(t, name, all, false);
        }
        if page.canvas.late() {
            page.look
                .note("drawing took too long; what comes last is missing");
        }
        if page.canvas.dropped() {
            page.look.note("a shape with too many points is missing");
        }
        Ok(page)
    }

    /// Draws the shapes of a tree. Those of masters and layouts leave out
    /// their placeholders.
    fn tree(&mut self, tree: &Element, part: &str, space: Space2, behind: bool) {
        let source = Source {
            part,
            group_fill: None,
            drawing: false,
        };
        for el in tree.elements() {
            if behind && placeholder(el).is_some() {
                continue;
            }
            self.shape(el, source, space, 0);
        }
    }

    fn background(&mut self, bg: &Element, part: &str) {
        let (w, h) = self.deck.size;
        let fill = if let Some(p) = bg.child(ns::P, "bgPr") {
            fill_of(p).map_or(Fill::None, |f| self.look.fill(f, None))
        } else if let Some(r) = bg.child(ns::P, "bgRef") {
            let ph = self.look.color_in(r, None);
            let i = number(r, "idx").unwrap_or(0.0) as u32;
            self.look.style_fill(i, ph)
        } else {
            return;
        };
        let source = Source {
            part,
            group_fill: None,
            drawing: false,
        };
        let frame = Frame {
            w,
            h,
            ..Frame::default()
        };
        let m = self.zoom;
        self.fill(&Outline::rect(0.0, 0.0, w, h), &m, &fill, frame, source);
        self.ground = Some((fill, part.to_owned()));
    }

    /// Draws something and remembers what it changed, if that was asked
    /// for: where a picture is, where words are, and what is not known
    /// because it could not be drawn.
    fn watched(&mut self, kind: Option<MarkKind>, name: &str, draw: impl FnOnce(&mut Self)) {
        let Some(watch) = &mut self.watch else {
            return draw(self);
        };
        (watch.before_text, watch.missing) = (None, false);
        let before = self.canvas.data.clone();
        draw(self);
        let Some(watch) = &mut self.watch else {
            return;
        };
        let (text, missing) = (watch.before_text.take(), watch.missing);
        let kinds = if missing {
            [Some((MarkKind::Unknown, &before)), None]
        } else {
            [
                kind.map(|k| (k, &before)),
                text.as_ref().map(|t| (MarkKind::Text, t)),
            ]
        };
        for (kind, before) in kinds.into_iter().flatten() {
            if watch.marks.len() < MAX_MARKS {
                let by = self.zoom.0;
                watch.marks.extend(Mark::between(
                    kind,
                    name,
                    before,
                    &self.canvas.data,
                    self.canvas.width,
                    (by[0], by[3]),
                ));
            }
        }
    }

    /// A group of the layout. A small one with drawn outlines, pictures or
    /// words is a sign, such as a logo, and counts as one.
    fn watched_group(&mut self, el: &Element, source: Source, space: Space2) {
        let Some(known) = self.watch.as_ref().map(|w| w.marks.len()) else {
            return self.group(el, source, space, 0);
        };
        let mut sign = false;
        el.walk(&mut |e| sign |= matches!(e.local(), "custGeom" | "pic" | "t"));
        let before = self.canvas.data.clone();
        self.group(el, source, space, 0);
        let (w, h) = self.deck.size;
        let by = self.zoom.0;
        let Some(watch) = self.watch.as_mut().filter(|_| sign) else {
            return;
        };
        if watch.marks[known..]
            .iter()
            .any(|m| m.kind == MarkKind::Unknown)
        {
            return;
        }
        let whole = Mark::between(
            MarkKind::Group,
            called(el),
            &before,
            &self.canvas.data,
            self.canvas.width,
            (by[0], by[3]),
        );
        if let Some(whole) = whole.filter(|m| m.is_small(w, h)) {
            watch.marks.truncate(known);
            if known < MAX_MARKS {
                watch.marks.push(whole);
            }
        }
    }

    /// Whether another shape may be drawn.
    fn count(&mut self) -> bool {
        self.shapes += 1;
        if self.shapes > self.deck.limits.max_shapes {
            self.look
                .note("the slide has too many shapes; the last ones are missing");
            return false;
        }
        !self.deck.late()
    }

    fn shape(&mut self, el: &Element, source: Source, space: Space2, depth: usize) {
        if is_hidden(el) {
            return;
        }
        if depth > MAX_DEPTH {
            self.look
                .note("groups that lie very deep in each other are missing");
            return;
        }
        match el.local() {
            "AlternateContent" => {
                // What older programs get instead of a formula is a picture
                // or plain text.
                let formula = el.child(ns::MC, "Choice").filter(|c| {
                    let mut math = false;
                    c.walk(&mut |e| math |= e.local() == "oMath");
                    math
                });
                if let Some(choice) = formula {
                    for e in choice.elements() {
                        self.shape(e, source, space, depth + 1);
                    }
                    return;
                }
                // Older programs get a picture of the ink.
                let ink = el
                    .child(ns::MC, "Choice")
                    .and_then(|c| c.child(ns::P, "contentPart"));
                if ink.is_some_and(|i| self.ink(i, source, space)) {
                    return;
                }
                let other = el
                    .child(ns::MC, "Fallback")
                    .filter(|f| f.elements().next().is_some());
                if let Some(other) = other {
                    for e in other.elements() {
                        self.shape(e, source, space, depth + 1);
                    }
                } else if let Some(choice) = el.child(ns::MC, "Choice") {
                    for e in choice.elements() {
                        self.shape(e, source, space, depth + 1);
                    }
                }
            }
            "grpSp" if depth == 0 => self.watched_group(el, source, space),
            "grpSp" => self.group(el, source, space, depth),
            "sp" | "cxnSp" | "pic" if self.count() => {
                let kind = (el.local() == "pic").then_some(MarkKind::Picture);
                self.watched(kind, called(el), |page| page.single(el, source, space));
            }
            "graphicFrame" if self.count() => {
                let kind = Some(MarkKind::Picture);
                self.watched(kind, called(el), |page| page.graphic(el, source, space));
            }
            "contentPart" if !self.ink(el, source, space) => self.look.note("ink is not drawn"),
            _ => {}
        }
    }

    /// Draws lines made by hand, as the picture they are.
    fn ink(&mut self, el: &Element, source: Source, space: Space2) -> bool {
        let Some(id) = el.attr_ns(ns::R, "id") else {
            return false;
        };
        let Some(name) = self.deck.package.target(source.part, id) else {
            return false;
        };
        let ink = self
            .deck
            .package
            .get(&name)
            .filter(|p| crate::ink::is_one(&p.data))
            .and_then(|p| kheru_ooxml::xml::parse(&p.data, &self.deck.limits.package).ok())
            .and_then(|root| crate::ink::read(&root).ok());
        let Some(xfrm) = el.elements().find(|e| e.local() == "xfrm") else {
            return false;
        };
        let shown = (self.canvas.width * self.canvas.height) as u64;
        let Some(ink) = ink.filter(|_| self.deck.picture(&name, shown).is_ok()) else {
            return false;
        };
        if !self.count() {
            return false;
        }
        // The frame is that of the points, with the width of the pen or
        // without; what the lines add goes beyond it.
        let per = 72.0 / 2540.0;
        let frame = frame_of(xfrm);
        let scale = |now: f64, own: f64| {
            let (own, edge) = (own * per, ink.edge * per);
            if own <= 0.0 || (own - 0.5..=own + 2.2 * edge + 0.5).contains(&now) {
                1.0
            } else {
                now / own
            }
        };
        let (sx, sy) = (scale(frame.w, ink.size.0), scale(frame.h, ink.size.1));
        let emu = |v: f64| format!("{:.0}", v * 12_700.0);
        let edge = ink.edge * per;
        let mut off = Element::new("a:off", ns::A);
        off.set_attr("x", emu(frame.x - edge * sx));
        off.set_attr("y", emu(frame.y - edge * sy));
        let mut ext = Element::new("a:ext", ns::A);
        ext.set_attr("cx", emu((ink.size.0 * per + 2.0 * edge) * sx));
        ext.set_attr("cy", emu((ink.size.1 * per + 2.0 * edge) * sy));
        let mut blip = Element::new("a:blip", ns::A);
        blip.attrs.push(kheru_ooxml::xml::Attr {
            name: "r:embed".into(),
            ns: Some(ns::R.into()),
            value: id.to_owned(),
        });
        let with = |name: &str, ns: &str, children: Vec<Element>| {
            let mut e = Element::new(name, ns);
            e.children = children
                .into_iter()
                .map(kheru_ooxml::xml::Node::Element)
                .collect();
            e
        };
        let mut form = Element::new("a:prstGeom", ns::A);
        form.set_attr("prst", "rect");
        let stretch = with("a:stretch", ns::A, vec![Element::new("a:fillRect", ns::A)]);
        let mut place = with("a:xfrm", ns::A, vec![off, ext]);
        place.attrs.clone_from(&xfrm.attrs);
        let picture = with(
            "p:pic",
            ns::P,
            vec![
                with("p:blipFill", ns::P, vec![blip, stretch]),
                with("p:spPr", ns::P, vec![place, form]),
            ],
        );
        self.watched(Some(MarkKind::Picture), called(el), |page| {
            page.single(&picture, source, space);
        });
        true
    }

    fn group(&mut self, el: &Element, source: Source, space: Space2, depth: usize) {
        let Some(props) = el.child(ns::P, "grpSpPr") else {
            return;
        };
        let Some(xfrm) = props.child(ns::A, "xfrm") else {
            for e in el.elements().skip(2) {
                self.shape(e, source, space, depth + 1);
            }
            return;
        };
        let frame = space.place(frame_of(xfrm));
        let of = |n: &str, a: &str| xfrm.child(ns::A, n).and_then(|e| length(e, a));
        let (cx, cy) = (
            of("chOff", "x").unwrap_or(frame.x),
            of("chOff", "y").unwrap_or(frame.y),
        );
        let by = |full: f64, inner: Option<f64>| match inner {
            Some(n) if n > 0.0 => full / n,
            _ => 1.0,
        };
        let scale = (
            by(frame.w, of("chExt", "cx")),
            by(frame.h, of("chExt", "cy")),
        );
        let inner = Space2 {
            m: space
                .m
                .then_inner(frame.matrix())
                .then_inner(Matrix::shift(-frame.x, -frame.y)),
            scale,
            shift: (frame.x - cx * scale.0, frame.y - cy * scale.1),
        };
        let fill = match fill_of(props).map(|f| self.look.fill(f, None)) {
            Some(Fill::Group) => source.group_fill.cloned(),
            Some(fill) => Some(GroupFill {
                fill,
                frame,
                m: self.zoom.then_inner(space.m).then_inner(frame.matrix()),
            }),
            None => None,
        };
        let effects = self.look.effects(props.child(ns::A, "effectLst"), None);
        if self.layers(&effects, false, "a group") {
            let m = self.zoom.then_inner(space.m).then_inner(frame.matrix());
            return self.layer(
                &effects,
                &m,
                (&frame, 0.0),
                &Stand::default(),
                None,
                |page| {
                    page.group(el, source, space, depth);
                },
            );
        }
        // What is in a group that is turned in space turns about its middle.
        let outer = self.camera.clone();
        if outer.is_none()
            && let Some(solid) = Solid::of(props.child(ns::A, "scene3d"), None, &self.look)
        {
            let m = self.zoom.then_inner(space.m).then_inner(frame.matrix());
            let center = m.apply(frame.w / 2.0, frame.h / 2.0);
            self.camera = Some((solid.plane(), center));
        }
        let source = Source {
            group_fill: fill.as_ref(),
            ..source
        };
        for e in el.elements() {
            self.shape(e, source, inner, depth + 1);
        }
        self.camera = outer;
    }

    /// A shape, a line or a picture.
    fn single(&mut self, el: &Element, source: Source, space: Space2) {
        // The shape itself, then the placeholders it follows.
        let (layout, master) = (self.layout.clone(), self.master.clone());
        let ph = placeholder(el);
        let mut chain = vec![el];
        if let Some(ph) = ph {
            let on_layout = layout.as_ref().and_then(|l| matching(tree(l)?, ph, true));
            chain.extend(on_layout);
            let ph = on_layout.and_then(placeholder).unwrap_or(ph);
            chain.extend(master.as_ref().and_then(|m| matching(tree(m)?, ph, false)));
        }
        let props: Vec<&Element> = chain.iter().filter_map(|e| properties(e)).collect();
        let Some(xfrm) = props.iter().find_map(|p| p.child(ns::A, "xfrm")) else {
            return;
        };
        let frame = space.place(frame_of(xfrm));
        let m = self.zoom.then_inner(space.m).then_inner(frame.matrix());
        let (w, h) = (frame.w, frame.h);

        // The outline.
        let geometry = props
            .iter()
            .flat_map(|p| p.elements())
            .find(|e| matches!(e.local(), "prstGeom" | "custGeom"));
        let mut name = "rect";
        let mut adjust = Vec::new();
        let mut room = None;
        let parts = match geometry {
            Some(g) if g.local() == "custGeom" => {
                let (parts, own) = custom::parts(g, w, h);
                room = own;
                parts
            }
            Some(g) => {
                name = g.attr("prst").unwrap_or("rect");
                let list = g.child(ns::A, "avLst");
                adjust = list
                    .into_iter()
                    .flat_map(Element::elements)
                    .take(20)
                    .filter_map(|a| {
                        let v = a.attr("fmla")?.strip_prefix("val ")?.trim().parse().ok()?;
                        Some((a.attr("name")?.to_owned(), v))
                    })
                    .collect();
                let f = preset::Frame {
                    w,
                    h,
                    adjust: &adjust,
                };
                preset::parts(name, &f).unwrap_or_else(|| {
                    self.look
                        .note(format!("the shape \"{name}\" is drawn as a rectangle"));
                    preset::parts("rect", &f).unwrap_or_default()
                })
            }
            None => preset::parts("rect", &preset::Frame { w, h, adjust: &[] }).unwrap_or_default(),
        };

        // Fill, line and effects, with the style of the theme behind them.
        let style = chain.iter().find_map(|e| e.child(ns::P, "style"));
        let styled = |look: &Look, n: &str| -> Option<(u32, Option<Rgba>)> {
            let r = style?.child(ns::A, n)?;
            let i = number(r, "idx").unwrap_or(0.0).clamp(0.0, 2000.0) as u32;
            Some((i, look.color_in(r, None)))
        };
        let mut fill = match props.iter().find_map(|p| fill_of(p)) {
            Some(f) => self.look.fill(f, None),
            None => styled(&self.look, "fillRef")
                .map_or(Fill::None, |(i, c)| self.look.style_fill(i, c)),
        };
        if el.local() == "pic" {
            let blip = el.child(ns::P, "blipFill");
            let picture = blip
                .and_then(|b| self.look.picture_fill(b, None))
                .unwrap_or_else(|| {
                    self.look
                        .note("a picture that is not in the file is missing");
                    Fill::None
                });
            // What is transparent in a picture shows its fill.
            if fill != Fill::None {
                self.parts(&parts, &m, &fill, None, &Effects::default(), frame, source);
            }
            fill = picture;
        } else if el.local() == "cxnSp" {
            fill = Fill::None;
        }
        let lines: Vec<&Element> = props.iter().filter_map(|p| p.child(ns::A, "ln")).collect();
        let line = self.look.line(&lines, styled(&self.look, "lnRef"));
        let effects = self.look.effects(
            props.iter().find_map(|p| p.child(ns::A, "effectLst")),
            styled(&self.look, "effectRef"),
        );
        let effects = if self.bare {
            Effects::default()
        } else {
            effects
        };
        let ends = fill == Fill::None
            && line
                .as_ref()
                .is_some_and(|l| l.head.is_some() || l.tail.is_some());
        let apart = if ends && !effects.soft.is_empty() {
            effects.clone()
        } else {
            Effects {
                mirror: effects.mirror,
                ..Effects::default()
            }
        };
        let own = |n| props.iter().find_map(|p| p.child(ns::A, n));
        let themed = styled(&self.look, "effectRef").and_then(|(i, _)| self.look.effect_style(i));
        let part = |n| own(n).or_else(|| themed?.child(ns::A, n));
        let body = Solid::of(part("scene3d"), part("sp3d"), &self.look);
        let of_text = chain
            .iter()
            .filter_map(|e| e.child(ns::P, "txBody")?.child(ns::A, "bodyPr"))
            .find(|b| b.child(ns::A, "scene3d").is_some() || b.child(ns::A, "sp3d").is_some());
        let words = of_text.and_then(|b| {
            Solid::of(
                b.child(ns::A, "scene3d"),
                b.child(ns::A, "sp3d"),
                &self.look,
            )
        });
        let (body, words) = match &self.camera {
            Some((group, _)) => (
                Some(body.map_or_else(|| group.clone(), |b| b.seen_as(group))),
                words.map(|w| w.seen_as(group)),
            ),
            None => (body, words),
        };
        let stand = Stand { body, words };
        if self.layers(&apart, stand != Stand::default(), "a shape") {
            self.bare = ends;
            // The outline reaches out of the shape by half its width.
            let rim = line.as_ref().map_or(0.0, |l| l.pen.width / 2.0);
            let center = self.camera.as_ref().map(|c| c.1);
            self.layer(&apart, &m, (&frame, rim), &stand, center, |page| {
                page.single(el, source, space);
            });
            self.bare = false;
            return;
        }
        if stand != Stand::default() && self.only.is_none() {
            self.look
                .note("a shape in space within something that is drawn as a whole is flat");
        }
        let ground = self
            .ground
            .clone()
            .filter(|_| yes(el, "useBgFill") == Some(true));
        if let Some((fill, part)) = ground {
            // A window to the background of the slide.
            let (w, h) = self.deck.size;
            let window = GroupFill {
                fill,
                frame: Frame {
                    w,
                    h,
                    ..Frame::default()
                },
                m: self.zoom,
            };
            let source = Source {
                part: &part,
                group_fill: Some(&window),
                ..source
            };
            let fill = Fill::Group;
            if self.only != Some(Only::Words) {
                self.parts(&parts, &m, &fill, line.as_ref(), &effects, frame, source);
            }
        } else if self.only != Some(Only::Words) {
            self.parts(&parts, &m, &fill, line.as_ref(), &effects, frame, source);
        }

        // The text.
        if self.only == Some(Only::Body) {
            return;
        }
        let Some(body) = el.child(ns::P, "txBody") else {
            return;
        };
        let bodies: Vec<&Element> = chain
            .iter()
            .filter_map(|e| e.child(ns::P, "txBody"))
            .collect();
        let kind = ph.map(|p| {
            let p = chain
                .get(1)
                .and_then(|l| placeholder(l))
                .filter(|_| p.attr("type").is_none())
                .unwrap_or(p);
            family(p.attr("type").unwrap_or("obj")).to_owned()
        });
        let mut styles = Styles {
            scale: 1.0,
            part: source.part,
            ..Styles::default()
        };
        styles
            .own
            .extend(bodies.iter().filter_map(|b| b.child(ns::A, "lstStyle")));
        if let Some(m) = &master
            && let Some(all) = m.child(ns::P, "txStyles")
            && let Some(kind) = &kind
        {
            styles.own.extend(all.child(
                ns::P,
                match kind.as_str() {
                    "title" => "titleStyle",
                    "body" => "bodyStyle",
                    _ => "otherStyle",
                },
            ));
        }
        let deck = self.deck;
        styles
            .usual
            .extend(deck.root.child(ns::P, "defaultTextStyle"));
        if let Some(font) = style.and_then(|s| s.child(ns::A, "fontRef")) {
            styles.color = self.look.color_in(font, None);
            styles.face = match font.attr("idx") {
                Some("major") => Some("+mj-lt"),
                Some("minor") => Some("+mn-lt"),
                _ => None,
            };
        }
        let mut inner = room.unwrap_or_else(|| text_frame(name, &adjust, w, h));
        // Text is never mirrored, and stands on its head if the shape does.
        let mut tm = self.zoom.then_inner(space.m).then_inner(frame.upright());
        let [a, b, c, d, ..] = tm.0;
        let mirrored = a * d - b * c < 0.0;
        // The room for it is mirrored with the shape. Standing on its head
        // it has changed sides already.
        if (frame.flip_h != frame.flip_v) != mirrored {
            inner.0 = w - inner.0 - inner.2;
        }
        if mirrored {
            tm = tm
                .then_inner(Matrix::shift(w, 0.0))
                .then_inner(Matrix::scale(-1.0, 1.0));
        }
        if let Some(watch) = &mut self.watch {
            watch.before_text = Some(self.canvas.data.clone());
        }
        self.body(body, &bodies, styles, inner, &tm);
    }

    /// Whether something has to be drawn by itself because of its effects.
    fn layers(&mut self, effects: &Effects, stands: bool, what: &str) -> bool {
        if (*effects == Effects::default() && !stands) || self.layered {
            return false;
        }
        if self.watch.is_some() {
            self.look
                .note(format!("the effects of {what} of the layout are not drawn"));
            return false;
        }
        if !effects.inner.is_empty() {
            self.look
                .note(format!("the shadow inside {what} is not drawn"));
        }
        true
    }

    /// Draws something by itself, and then its shadows, its reflection and
    /// it over what is there. It reaches out of its frame by its rim.
    fn layer(
        &mut self,
        effects: &Effects,
        m: &Matrix,
        (frame, rim): (&Frame, f64),
        stand: &Stand,
        center: Option<(f64, f64)>,
        draw: impl Fn(&mut Self),
    ) {
        if self.canvas.late() {
            return;
        }
        self.layered = true;
        let below = std::mem::take(&mut self.canvas.data);
        let alone = |page: &mut Self, only: Option<Only>| {
            page.only = only;
            let [black, white] = [0u8, 255].map(|ground| {
                page.canvas.data = vec![ground; below.len()];
                draw(page);
                std::mem::take(&mut page.canvas.data)
            });
            page.only = None;
            crate::canvas::Layer::between(&black, &white, page.canvas.width)
        };
        let layer = if *stand == Stand::default() {
            alone(self, None)
        } else {
            let center = center.unwrap_or_else(|| m.apply(frame.w / 2.0, frame.h / 2.0));
            let (body, words) = (
                alone(self, Some(Only::Body)),
                alone(self, Some(Only::Words)),
            );
            let size = (self.canvas.width, self.canvas.height);
            let put = |flat: Option<crate::canvas::Layer>, solid: Option<&Solid>| {
                let (Some(flat), Some(solid)) = (flat.as_ref(), solid) else {
                    return flat;
                };
                solid.stand(flat, center, self.zoom.size(), size, || self.canvas.late())
            };
            let body = put(body, stand.body.as_ref());
            // Words on a shape go with it and keep their colour.
            let with = stand.body.as_ref().map(Solid::plane);
            let words = put(words, stand.words.as_ref().or(with.as_ref()));
            match (body, words) {
                (Some(b), Some(w)) => {
                    let [black, white] = [0u8, 255].map(|ground| {
                        self.canvas.data = vec![ground; below.len()];
                        self.canvas.lay(&b);
                        self.canvas.lay(&w);
                        std::mem::take(&mut self.canvas.data)
                    });
                    crate::canvas::Layer::between(&black, &white, self.canvas.width)
                }
                (b, w) => b.or(w),
            }
        };
        self.canvas.data = below;
        self.layered = false;
        let Some(mut layer) = layer else {
            return;
        };
        let zoom = self.zoom.0;
        let size = self.zoom.size();
        for soft in &effects.soft {
            if self.canvas.late() {
                return;
            }
            let mut cover = layer.cover().blurred((soft.blur + soft.grow * 2.0) * size);
            if soft.grow > 0.0 {
                // A glow is still strong some way from the edge.
                for a in &mut cover.alpha {
                    *a = a.saturating_mul(4);
                }
            }
            cover.left += (soft.dx * zoom[0]).round() as i64;
            cover.top += (soft.dy * zoom[3]).round() as i64;
            self.canvas
                .paint(&cover, &Paint::Solid(soft.color), &Matrix::ONE);
        }
        if effects.edge > 0.0 {
            let cover = layer.cover().softened(effects.edge * size);
            layer = layer.within(&cover);
        }
        if let Some(mirror) = effects.mirror {
            let corners = [
                (0.0, 0.0),
                (frame.w, 0.0),
                (0.0, frame.h),
                (frame.w, frame.h),
            ]
            .map(|(x, y)| m.apply(x, y).1);
            let top = corners.into_iter().fold(f64::INFINITY, f64::min);
            let bottom = corners.into_iter().fold(f64::NEG_INFINITY, f64::max) + rim * m.size();
            let high = (bottom - top).max(1.0);
            let ((from, to), (start, end)) = (mirror.strong, mirror.reach);
            let height = self.canvas.height;
            let image = layer.mirrored(bottom, mirror.gap * zoom[3], height, |below| {
                let at = below / high;
                if at > end.max(start) {
                    return 0.0;
                }
                let done = ((at - start) / (end - start).max(1e-6)).clamp(0.0, 1.0);
                from + (to - from) * done
            });
            if let Some(image) = image.filter(|_| !self.canvas.late()) {
                self.canvas.lay(&image.blurred(mirror.blur * size));
            }
        }
        if !self.wordless {
            self.canvas.lay(&layer);
        }
    }

    /// Draws the parts of a shape.
    #[allow(clippy::too_many_arguments)]
    fn parts(
        &mut self,
        parts: &[Part],
        m: &Matrix,
        fill: &Fill,
        line: Option<&Line>,
        effects: &Effects,
        frame: Frame,
        source: Source,
    ) {
        // A group may give the fill: then it goes over the whole group.
        let filled = *fill != Fill::None;
        for soft in &effects.soft {
            if soft.color[3] == 0 {
                continue;
            }
            // Shadows fall in the direction of the slide, not of the shape.
            let [a, b, c, d, e, f] = m.0;
            let z = self.zoom.0;
            let at = Matrix([a, b, c, d, e + z[0] * soft.dx, f + z[3] * soft.dy]);
            let blur = soft.blur * self.zoom.size();
            // One shadow for all parts, not one over the other.
            let mut all = Vec::new();
            for part in parts {
                let mut covers = Vec::new();
                if part.fill && filled {
                    covers.extend(self.canvas.cover(&part.outline, &at, None));
                }
                if part.stroke
                    && let Some(l) = line
                {
                    covers.extend(self.canvas.cover(&part.outline, &at, Some(&l.pen)));
                }
                if soft.grow > 0.0
                    && part.stroke
                    && !filled
                    && let Some(l) = line
                {
                    let mut pen = l.pen.clone();
                    pen.width += soft.grow * 2.0;
                    covers.extend(self.canvas.cover(&part.outline, &at, Some(&pen)));
                }
                if soft.grow > 0.0 && part.fill && filled {
                    let pen = crate::canvas::Pen {
                        width: soft.grow * 2.0,
                        dash: Vec::new(),
                        cap: zeno::Cap::Round,
                        join: zeno::Join::Round,
                        ..Default::default()
                    };
                    covers.extend(self.canvas.cover(&part.outline, &at, Some(&pen)));
                }
                // A line of the colour of the fill adds little to the shadow.
                if filled && soft.grow == 0.0 {
                    covers.truncate(1);
                }
                all.extend(covers);
            }
            if let Some(whole) = crate::canvas::Cover::joined(&all) {
                let whole = whole.blurred(blur);
                self.canvas.paint(&whole, &Paint::Solid(soft.color), &at);
            }
        }
        for part in parts {
            if part.fill && filled {
                if effects.edge > 0.0 {
                    let by = effects.edge * self.zoom.size();
                    if let Some(c) = self.canvas.cover(&part.outline, m, None) {
                        let c = c.softened(by);
                        self.cover(&c, m, &fill.shaded(part.shade), frame, source);
                    }
                } else {
                    let fill = fill.shaded(part.shade);
                    self.fill(&part.outline, m, &fill, frame, source);
                }
                for soft in &effects.inner {
                    let [a, b, c, d, e, f] = m.0;
                    let z = self.zoom.0;
                    let at = Matrix([a, b, c, d, e - z[0] * soft.dx, f - z[3] * soft.dy]);
                    if let Some(whole) = self.canvas.cover(&part.outline, m, None)
                        && let Some(hole) = self.canvas.cover(&part.outline, &at, None)
                    {
                        let hole = hole.blurred(soft.blur * self.zoom.size());
                        self.canvas
                            .paint(&whole.without(&hole), &Paint::Solid(soft.color), m);
                    }
                }
            }
            if part.stroke
                && let Some(l) = line
            {
                self.line(&part.outline, m, l, frame, source);
            }
        }
    }

    fn fill(&mut self, o: &Outline, m: &Matrix, fill: &Fill, frame: Frame, source: Source) {
        if let Some(c) = self.canvas.cover(o, m, None) {
            self.cover(&c, m, fill, frame, source);
        }
    }

    /// Paints what is covered with a fill laid out in a frame.
    fn cover(
        &mut self,
        cover: &crate::canvas::Cover,
        m: &Matrix,
        fill: &Fill,
        frame: Frame,
        source: Source,
    ) {
        let (w, h) = (frame.w, frame.h);
        let paint = match fill {
            Fill::None => return,
            Fill::Solid(c) => Paint::Solid(*c),
            Fill::Linear {
                stops,
                angle,
                scaled,
            } => {
                let mut a = angle.to_radians();
                if *scaled && w > 0.0 && h > 0.0 {
                    a = (a.sin() * h).atan2(a.cos() * w);
                }
                let (s, c) = a.sin_cos();
                // Long enough to reach the corners.
                let half = (w * c.abs() + h * s.abs()) / 2.0;
                Paint::Linear {
                    stops: stops.clone(),
                    from: (w / 2.0 - c * half, h / 2.0 - s * half),
                    to: (w / 2.0 + c * half, h / 2.0 + s * half),
                }
            }
            Fill::Path {
                stops,
                center,
                square,
            } => {
                let at = (center.0 * w, center.1 * h);
                let (rx, ry) = (at.0.max(w - at.0), at.1.max(h - at.1));
                // A circle is one also in a long shape, and goes through the
                // furthest corner.
                let reach = if *square {
                    (rx, ry)
                } else {
                    (rx.hypot(ry), rx.hypot(ry))
                };
                Paint::Radial {
                    stops: stops.clone(),
                    center: at,
                    reach,
                    square: *square,
                }
            }
            Fill::Pattern { tile, fore, back } => Paint::Pattern {
                tile: *tile,
                fore: *fore,
                back: *back,
            },
            Fill::Group => {
                // It goes over the whole group, not over each shape.
                if let Some(g) = source.group_fill
                    && g.fill != Fill::Group
                {
                    self.cover(cover, &g.m, &g.fill, g.frame, source);
                }
                return;
            }
            Fill::Picture {
                id,
                crop,
                inset,
                opacity,
                tile,
                changes,
                themed,
            } => {
                let part = if *themed { &self.theme } else { source.part };
                let name = self.deck.package.target(part, id);
                let shown = (self.canvas.width * self.canvas.height) as u64;
                let found = name
                    .ok_or("it is not in the file")
                    .and_then(|n| self.deck.picture(&n, shown));
                let mut pixels = match found {
                    Ok(p) => p,
                    Err(why) => {
                        self.look
                            .note(format!("a picture is shown as a grey box: {why}"));
                        let grey = self.not_drawn();
                        self.canvas.paint(cover, &Paint::Solid(grey), m);
                        return;
                    }
                };
                for what in &pixels.notes {
                    self.look
                        .note(format!("not as it should be in a drawing: {what}"));
                }
                let (cw, ch) = (
                    (1.0 - crop[0] - crop[2]).max(1.0e-3),
                    (1.0 - crop[1] - crop[3]).max(1.0e-3),
                );
                let (x, y) = (inset[0] * w, inset[1] * h);
                let (iw, ih) = (
                    (1.0 - inset[0] - inset[2]).max(1.0e-3) * w,
                    (1.0 - inset[1] - inset[3]).max(1.0e-3) * h,
                );
                let (fw, fh) = (iw / cw, ih / ch);
                let mut at = (x - crop[0] * fw, y - crop[1] * fh, fw, fh);
                if let Some(t) = tile {
                    let (tw, th) = (
                        (pixels.natural.0 * t.scale.0).max(0.1),
                        (pixels.natural.1 * t.scale.1).max(0.1),
                    );
                    at = (
                        (w - tw) * t.at.0 + t.shift.0,
                        (h - th) * t.at.1 + t.shift.1,
                        tw,
                        th,
                    );
                }
                let (fw, fh) = (at.2, at.3);
                // A picture shown small is made smaller first, so that no
                // pixel is passed over.
                let size = m.size();
                while pixels.width > 2
                    && pixels.height > 2
                    && pixels.width as f64 > 2.0 * fw * size
                    && pixels.height as f64 > 2.0 * fh * size
                {
                    pixels = pixels.half();
                }
                let paint = Paint::Picture {
                    pixels: &pixels,
                    frame: at,
                    opacity: *opacity,
                    tiles: tile.map(|t| t.mirror),
                    changes,
                };
                self.canvas.paint(cover, &paint, m);
                return;
            }
        };
        self.canvas.paint(cover, &paint, m);
    }

    /// Draws a line with its ends.
    fn line(&mut self, o: &Outline, m: &Matrix, line: &Line, frame: Frame, source: Source) {
        let mut body = o.clone();
        let mut ends = Outline::default();
        let mut strokes = Outline::default();
        let closed = matches!(o.0.last(), Some(Step::Close));
        if !closed && (line.head.is_some() || line.tail.is_some()) {
            // A thin line still gets ends that can be seen.
            let w = line.pen.width.max(2.0);
            for (end, first) in [(line.head, true), (line.tail, false)] {
                let Some(end) = end else { continue };
                let Some((tip, dir, far)) = direction(&body, first) else {
                    continue;
                };
                let (l, half) = (end.length * w, end.width * w / 2.0);
                let at = |along: f64, across: f64| {
                    (
                        tip.0 - dir.0 * along - dir.1 * across,
                        tip.1 - dir.1 * along + dir.0 * across,
                    )
                };
                let mut back = 0.0;
                match end.kind {
                    EndKind::Triangle => {
                        ends.figure(&[tip, at(l, half), at(l, -half)]);
                        back = l * 0.8;
                    }
                    EndKind::Stealth => {
                        ends.figure(&[tip, at(l, half), at(l * 0.6, 0.0), at(l, -half)]);
                        back = l * 0.5;
                    }
                    EndKind::Diamond => {
                        ends.figure(&[
                            at(-l / 2.0, 0.0),
                            at(0.0, half),
                            at(l / 2.0, 0.0),
                            at(0.0, -half),
                        ]);
                    }
                    EndKind::Oval => {
                        ends.add_ellipse(tip.0 - half, tip.1 - half, 2.0 * half, 2.0 * half);
                    }
                    EndKind::Arrow => {
                        let (a, b) = (at(l, half), at(l, -half));
                        strokes.0.extend([
                            Step::Move(a.0, a.1),
                            Step::Line(tip.0, tip.1),
                            Step::Line(b.0, b.1),
                        ]);
                    }
                }
                // Never back beyond the point before.
                shorten(&mut body, first, dir, back.min(far));
            }
        }
        let pen = &line.pen;
        if let Some(c) = self.canvas.cover(&body, m, Some(pen)) {
            self.cover(&c, m, &line.fill, frame, source);
        }
        if !ends.0.is_empty() {
            self.fill(&ends, m, &line.fill, frame, source);
        }
        if !strokes.0.is_empty() {
            let pen = crate::canvas::Pen {
                dash: Vec::new(),
                ..pen.clone()
            };
            if let Some(c) = self.canvas.cover(&strokes, m, Some(&pen)) {
                self.cover(&c, m, &line.fill, frame, source);
            }
        }
    }

    /// Draws the text of a shape in its frame: x, y, width, height.
    fn body(
        &mut self,
        body: &Element,
        bodies: &[&Element],
        mut styles: Styles,
        frame: (f64, f64, f64, f64),
        m: &Matrix,
    ) {
        let props: Vec<&Element> = bodies
            .iter()
            .filter_map(|b| b.child(ns::A, "bodyPr"))
            .collect();
        let attr = |n: &str| props.iter().find_map(|p| p.attr(n));
        let inset = |n: &str, usual: f64| props.iter().find_map(|p| length(p, n)).unwrap_or(usual);
        let fit = props.iter().find_map(|p| {
            p.elements()
                .find(|e| matches!(e.local(), "normAutofit" | "noAutofit" | "spAutoFit"))
        });
        if let Some(f) = fit.filter(|f| f.local() == "normAutofit") {
            styles.scale = share(f, "fontScale").unwrap_or(1.0).clamp(0.01, 10.0);
            styles.less = share(f, "lnSpcReduction").unwrap_or(0.0).clamp(0.0, 0.9);
        }
        if props.iter().any(|p| {
            p.child(ns::A, "prstTxWarp")
                .is_some_and(|w| w.attr("prst").is_some_and(|n| n != "textNoShape"))
        }) {
            self.look.note("bent text is drawn straight");
        }
        let paras = self.paragraphs(body, &styles);
        if paras
            .iter()
            .all(|p| p.bullet.is_none() && p.spans.iter().all(|s| s.text.trim().is_empty()))
        {
            return;
        }
        let (mut x, mut y, mut w, mut h) = frame;
        let mut m = *m;
        // Text that runs downwards or upwards: the frame lies on its side.
        let turned = match attr("vert") {
            Some("vert" | "eaVert") => Some(90.0),
            Some("vert270") => Some(-90.0),
            Some("horz") | None => None,
            Some(_) => {
                self.look.note("stacked text is drawn in lines");
                None
            }
        };
        if let Some(turn) = turned {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            m = m.then_inner(Matrix::turn(turn, cx, cy));
            (x, y, w, h) = (cx - h / 2.0, cy - w / 2.0, h, w);
        }
        if let Some(turn) = props.iter().find_map(|p| number(p, "rot")) {
            m = m.then_inner(Matrix::turn(turn / 60_000.0, x + w / 2.0, y + h / 2.0));
        }
        let (l, t, r, b) = (
            inset("lIns", 7.2),
            inset("tIns", 3.6),
            inset("rIns", 7.2),
            inset("bIns", 3.6),
        );
        let frame = (x + l, y + t, (w - l - r).max(1.0), (h - t - b).max(0.0));
        let columns = attr("numCol")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 16);
        let gap = inset("spcCol", 0.0);
        let wraps = attr("wrap") != Some("none");
        let width = (frame.2 - gap * (columns - 1) as f64) / columns as f64;
        let laid = text::lay(&paras, wraps.then_some(width), styles.scale, styles.less);
        self.tell_cut(&laid);
        let anchor = match attr("anchor") {
            Some("ctr") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        };
        let middle = attr("anchorCtr").is_some_and(|v| v == "1" || v == "true");
        let whole = laid.draw(
            &mut self.canvas,
            &m,
            &paras,
            (frame.0, frame.1, width, frame.3),
            anchor,
            (columns, gap),
            middle,
        );
        self.tell_missing(whole);
    }

    fn tell_cut(&self, laid: &text::Laid) {
        if laid.cut {
            self.look.note("the end of a very long text is missing");
        }
    }

    pub fn tell_missing(&self, whole: bool) {
        if !whole {
            self.look
                .note("characters the font of the pictures lacks are drawn as boxes");
        }
    }

    /// Reads the paragraphs of a text with everything that gives them style.
    fn paragraphs(&self, body: &Element, styles: &Styles) -> Vec<Para> {
        let mut out = Vec::new();
        // The numbers of lists, by level.
        let mut counts: [(String, u32); 9] = Default::default();
        for (i, p) in body.children_named(ns::A, "p").enumerate() {
            if i == 20_000 {
                self.look.note("the end of a very long text is missing");
                break;
            }
            if self.canvas.late() {
                break;
            }
            let own = p.child(ns::A, "pPr");
            let level = own
                .and_then(|o| number(o, "lvl"))
                .unwrap_or(0.0)
                .clamp(0.0, 8.0) as usize;
            let (near, far) = (of_level(&styles.own, level), of_level(&styles.usual, level));
            let all: Vec<&Element> = own
                .into_iter()
                .chain(near.iter().copied())
                .chain(far.iter().copied())
                .collect();
            let chars = Chars {
                near: near
                    .iter()
                    .filter_map(|l| l.child(ns::A, "defRPr"))
                    .collect(),
                far: far
                    .iter()
                    .filter_map(|l| l.child(ns::A, "defRPr"))
                    .collect(),
                styles,
            };
            let space = |name: &str| -> Option<Space> {
                let e = all.iter().find_map(|l| l.child(ns::A, name))?;
                let inner = e.elements().next()?;
                Some(match inner.local() {
                    "spcPct" => Space::Share(share(inner, "val")?.clamp(0.0, 100.0)),
                    _ => Space::Points((number(inner, "val")? / 100.0).clamp(0.0, 4000.0)),
                })
            };
            let lengths = |n: &str| all.iter().find_map(|l| length(l, n)).unwrap_or(0.0);
            let mut spans = Vec::new();
            let mut middle = None;
            for r in p.elements().take(20_000) {
                let props = r.child(ns::A, "rPr");
                let text = match r.local() {
                    "r" => r.child(ns::A, "t").map(Element::text).unwrap_or_default(),
                    "br" => "\n".to_owned(),
                    "fld" => match r.attr("type") {
                        Some("slidenum") => self.number.to_string(),
                        _ => r.child(ns::A, "t").map(Element::text).unwrap_or_default(),
                    },
                    "m" => {
                        middle = self.formula(r, &chars, &mut spans).or(middle);
                        continue;
                    }
                    _ => continue,
                };
                self.spans(&text, props, &chars, &mut spans);
            }
            let end = self.span("", p.child(ns::A, "endParaRPr"), &chars);
            let first = spans.first().unwrap_or(&end).clone();
            let shows = spans.iter().any(|s| !s.text.trim().is_empty());
            let mut bullet = shows
                .then(|| self.bullet(&all, &first, &mut counts, level, styles.scale))
                .flatten();
            // A picture the paragraph itself names; one of a layout or
            // master is drawn as a dot.
            if let Some(b) = &mut bullet
                && let Some(blip) = own.and_then(|o| o.path(ns::A, &["buBlip", "blip"]))
            {
                let shown = (self.canvas.width * self.canvas.height) as u64;
                b.picture = blip
                    .attr_ns(ns::R, "embed")
                    .and_then(|id| self.deck.package.target(styles.part, id))
                    .and_then(|n| self.deck.picture(&n, shown).ok());
            }
            if shows && bullet.is_none() {
                counts[level] = Default::default();
            }
            let tabs = all.iter().find_map(|l| l.child(ns::A, "tabLst"));
            out.push(Para {
                bullet,
                align: match all.iter().find_map(|l| l.attr("algn")) {
                    _ if middle.is_some() => middle.unwrap_or_default(),
                    Some("ctr") => Align::Center,
                    Some("r") => Align::Right,
                    Some("just" | "dist" | "justLow") => Align::Justify,
                    _ if all.iter().find_map(|l| yes(l, "rtl")) == Some(true) => Align::Right,
                    _ => Align::Left,
                },
                rtl: all.iter().find_map(|l| yes(l, "rtl")) == Some(true),
                margin: lengths("marL"),
                right: lengths("marR"),
                indent: lengths("indent"),
                leading: space("lnSpc").unwrap_or(Space::Share(1.0)),
                before: space("spcBef").unwrap_or(Space::Points(0.0)),
                after: space("spcAft").unwrap_or(Space::Points(0.0)),
                tabs: tabs
                    .into_iter()
                    .flat_map(Element::elements)
                    .take(32)
                    .filter_map(|t| length(t, "pos"))
                    .collect(),
                size: if spans.is_empty() {
                    end.size
                } else {
                    first.size
                },
                face: first.face.clone(),
                spans,
            });
        }
        out
    }

    /// The style of a run; its text is filled in by the caller.
    fn span(&self, text: &str, own: Option<&Element>, chars: &Chars) -> Span {
        let styles = chars.styles;
        let near = || own.into_iter().chain(chars.near.iter().copied());
        let all = || near().chain(chars.far.iter().copied());
        let flag = |n: &str| all().find_map(|e| yes(e, n));
        let solid = |e: &Element| -> Option<Rgba> {
            match self.look.fill(fill_of(e)?, None) {
                Fill::Solid(c) => Some(c),
                Fill::Linear { stops, .. } | Fill::Path { stops, .. } => {
                    self.look
                        .note("text with a gradient is drawn in one colour");
                    stops.first().map(|s| s.1)
                }
                Fill::None => Some([0; 4]),
                _ => None,
            }
        };
        let link = own.and_then(|o| o.child(ns::A, "hlinkClick"));
        // A link has the colour of links, unless it says that it keeps its own.
        let keeps = link.is_some_and(|l| {
            let mut keeps = false;
            l.walk(&mut |e| keeps |= e.local() == "hlinkClr" && e.attr("val") == Some("tx"));
            keeps
        });
        let linked = link
            .filter(|_| !keeps)
            .and_then(|_| self.look.slot("hlink"))
            .map(|[r, g, b]| [r, g, b, 255]);
        let color = linked
            .or_else(|| near().find_map(solid))
            .or(styles.color)
            .or_else(|| chars.far.iter().find_map(|e| solid(e)))
            .or_else(|| {
                let [r, g, b] = self.look.slot("tx1")?;
                Some([r, g, b, 255])
            })
            .unwrap_or([0, 0, 0, 255]);
        let face = |e: &'_ Element| -> Option<String> {
            let name = e.child(ns::A, "latin")?.attr("typeface")?;
            Some(self.look.typeface(name).to_owned())
        };
        let face = near()
            .find_map(face)
            .or_else(|| styles.face.map(|f| self.look.typeface(f).to_owned()))
            .or_else(|| chars.far.iter().find_map(|e| face(e)))
            .unwrap_or_else(|| self.look.typeface("+mn-lt").to_owned());
        if fonts::is_missing(&face) {
            let name: String = face.chars().take(60).collect();
            self.look.note(format!(
                "the font \"{name}\" is not at hand; its text is set in another one"
            ));
        }
        let edge = near()
            .find_map(|e| e.child(ns::A, "ln"))
            .and_then(|l| self.look.line(&[l], None))
            .and_then(|l| match l.fill {
                Fill::Solid(c) => Some((l.pen.width, c)),
                _ => None,
            });
        if near()
            .find_map(|e| e.child(ns::A, "effectLst"))
            .is_some_and(|e| e.elements().next().is_some())
        {
            self.look
                .note("shadows and other effects of text are not drawn");
        }
        let raise = own.and_then(|o| share(o, "baseline")).unwrap_or(0.0);
        let size = all().find_map(|e| number(e, "sz")).unwrap_or(1800.0) / 100.0;
        // PowerPoint rounds sizes an automatic fit made to whole points.
        let mut size = if styles.scale == 1.0 {
            size
        } else {
            size * styles.scale
        }
        .clamp(0.5, 4000.0);
        if raise != 0.0 {
            size *= 0.66;
        }
        let bold = flag("b").or(styles.bold).unwrap_or(false);
        let heavy = face.to_ascii_lowercase();
        Span {
            text: text.to_owned(),
            size,
            bold: bold || heavy.contains("semibold") || heavy.contains("black"),
            italic: flag("i").or(styles.italic).unwrap_or(false),
            underline: link.is_some()
                || all().find_map(|e| e.attr("u")).is_some_and(|u| u != "none"),
            strike: all()
                .find_map(|e| e.attr("strike"))
                .is_some_and(|u| u != "noStrike"),
            color,
            highlight: own
                .and_then(|o| o.child(ns::A, "highlight"))
                .and_then(|h| self.look.color_in(h, None)),
            raise: if raise == 0.0 { 0.0 } else { raise / 0.66 },
            tracking: all().find_map(|e| number(e, "spc")).unwrap_or(0.0) / 100.0,
            face: Face::of(&face),
            edge,
            formula: None,
            picture: None,
        }
    }

    /// Adds a formula. One that stands by itself says how it is set.
    fn formula(&self, el: &Element, chars: &Chars, out: &mut Vec<Span>) -> Option<Align> {
        let para = el.elements().find(|e| e.local() == "oMathPara");
        let mut first = None;
        el.walk(&mut |e| {
            if first.is_none() && e.is(ns::A, "rPr") {
                first = Some(e);
            }
        });
        let base = self.span(OBJECT, first, chars);
        let run = |props: &Element, _: &Span| self.span("", Some(props), chars);
        for (i, math) in para
            .unwrap_or(el)
            .elements()
            .filter(|e| e.local() == "oMath")
            .take(1000)
            .enumerate()
        {
            if i > 0 && para.is_some() {
                out.push(Span {
                    text: "\n".into(),
                    ..base.clone()
                });
            }
            let left = self.formulas.get();
            if left == 0 || self.canvas.late() {
                self.look
                    .note("there are too many formulas; the last ones are missing");
                break;
            }
            let formula = math::lay(math, &base, para.is_some(), &run);
            let steps: usize = formula.marks.iter().map(|(o, _)| o.0.len()).sum();
            self.formulas.set(left.saturating_sub(steps));
            out.push(Span {
                formula: Some(formula),
                picture: None,
                ..base.clone()
            });
        }
        let mut side = Align::Center;
        para?.walk(&mut |e| {
            if e.local() == "jc" {
                side = match e.attrs.first().map(|a| a.value.as_str()) {
                    Some("left") => Align::Left,
                    Some("right") => Align::Right,
                    _ => side,
                };
            }
        });
        Some(side)
    }

    /// Adds a run, with capitals as they are set.
    fn spans(&self, text: &str, own: Option<&Element>, chars: &Chars, out: &mut Vec<Span>) {
        let start = out.len();
        let span = self.span("", own, chars);
        let text = text.replace(['\u{b}', '\r'], "\n");
        let caps = own
            .into_iter()
            .chain(chars.near.iter().copied())
            .chain(chars.far.iter().copied())
            .find_map(|e| e.attr("cap"))
            .unwrap_or("none");
        match caps {
            "all" => out.push(Span {
                text: text.to_uppercase(),
                ..span
            }),
            "small" => {
                // Small letters become smaller capitals.
                let mut rest = text.as_str();
                while let Some(first) = rest.chars().next() {
                    let small = first.is_lowercase();
                    let end = rest
                        .find(|c: char| c.is_lowercase() != small)
                        .unwrap_or(rest.len());
                    let (head, tail) = rest.split_at(end);
                    out.push(Span {
                        text: head.to_uppercase(),
                        size: if small { span.size * 0.8 } else { span.size },
                        ..span.clone()
                    });
                    rest = tail;
                }
            }
            _ => out.push(Span { text, ..span }),
        }
        // Arabic, Hebrew and the writing of East Asia have typefaces of
        // their own.
        if out[start..]
            .iter()
            .any(|s| s.text.chars().any(|c| script_of(c).is_some()))
        {
            for span in out.split_off(start) {
                self.by_script(span, own, chars, out);
            }
        }
    }

    /// Parts text where its writing changes, each part with its typeface.
    fn by_script(&self, span: Span, own: Option<&Element>, chars: &Chars, out: &mut Vec<Span>) {
        let mut at = 0;
        let mut script = None;
        let mut push = |range: std::ops::Range<usize>, script: Option<(&'static str, bool)>| {
            let text = &span.text[range];
            if text.is_empty() {
                return;
            }
            let face = script.and_then(|s| self.face_of_script(s, own, chars));
            out.push(Span {
                text: text.to_owned(),
                face: face.unwrap_or_else(|| span.face.clone()),
                ..span.clone()
            });
        };
        for (i, c) in span.text.char_indices() {
            // Spaces and signs belong to what is around them.
            if !c.is_alphanumeric() && script_of(c).is_none() {
                continue;
            }
            let new = script_of(c);
            if new != script {
                push(at..i, script);
                (at, script) = (i, new);
            }
        }
        push(at..span.text.len(), script);
    }

    /// The typeface for a script, if one is named.
    fn face_of_script(
        &self,
        (script, complex): (&'static str, bool),
        own: Option<&Element>,
        chars: &Chars,
    ) -> Option<Face> {
        let tag = if complex { "cs" } else { "ea" };
        let of = |e: &Element| Some(e.child(ns::A, tag)?.attr("typeface")?.to_owned());
        let near = own.into_iter().chain(chars.near.iter().copied());
        let name = near
            .map(of)
            .chain([chars
                .styles
                .face
                .and_then(|f| f.strip_suffix("-lt"))
                .map(|f| format!("{f}-{tag}"))])
            .chain(chars.far.iter().copied().map(of))
            .flatten()
            .next()
            .unwrap_or_else(|| format!("+mn-{tag}"));
        let found = self.look.typeface(&name);
        let found = if found.is_empty() {
            self.look.script_face(name.starts_with("+mj"), script)?
        } else {
            found
        };
        // A face that is not at hand is no better than that of the rest.
        fonts::family(found).map(|_| Face::of(found))
    }

    /// The mark in front of a paragraph.
    fn bullet(
        &self,
        all: &[&Element],
        first: &Span,
        counts: &mut [(String, u32); 9],
        level: usize,
        scale: f64,
    ) -> Option<Span> {
        let kind = all
            .iter()
            .flat_map(|l| l.elements())
            .find(|e| matches!(e.local(), "buNone" | "buChar" | "buAutoNum" | "buBlip"))?;
        let text = match kind.local() {
            "buChar" => {
                let font = all
                    .iter()
                    .flat_map(|l| l.elements())
                    .find(|e| matches!(e.local(), "buFont" | "buFontTx"))
                    .and_then(|f| f.attr("typeface"))
                    .unwrap_or_default();
                symbol(kind.attr("char")?, font)
            }
            "buAutoNum" => {
                let scheme = kind.attr("type").unwrap_or("arabicPeriod");
                let start = number(kind, "startAt").unwrap_or(1.0).clamp(0.0, 32_767.0) as u32;
                let key = format!("{scheme} {start}");
                let count = &mut counts[level];
                if count.0 == key {
                    count.1 += 1;
                } else {
                    *count = (key, start);
                }
                let n = count.1;
                for deeper in &mut counts[level + 1..] {
                    *deeper = Default::default();
                }
                numeral(n, scheme)
            }
            "buBlip" => "•".to_owned(),
            _ => return None,
        };
        let props = || all.iter().flat_map(|l| l.elements());
        let size = props()
            .find_map(|e| match e.local() {
                "buSzPct" => Some(first.size * share(e, "val")?.clamp(0.25, 4.0)),
                "buSzPts" => Some(number(e, "val")? / 100.0 * scale),
                "buSzTx" => Some(first.size),
                _ => None,
            })
            .unwrap_or(first.size);
        let color = props()
            .find_map(|e| match e.local() {
                "buClr" => self.look.color_in(e, None),
                "buClrTx" => Some(first.color),
                _ => None,
            })
            .unwrap_or(first.color);
        let numbered = kind.local() == "buAutoNum";
        Some(Span {
            text,
            size: size.clamp(0.5, 4000.0),
            color,
            bold: first.bold && numbered,
            italic: first.italic && numbered,
            underline: false,
            strike: false,
            highlight: None,
            raise: 0.0,
            tracking: 0.0,
            face: if numbered {
                first.face.clone()
            } else {
                Face::ARIAL
            },
            edge: first.edge.filter(|_| numbered),
            formula: None,
            picture: None,
        })
    }

    /// A table, a chart or something else in a frame.
    fn graphic(&mut self, el: &Element, source: Source, space: Space2) {
        let Some(xfrm) = el.child(ns::P, "xfrm") else {
            return;
        };
        let frame = space.place(frame_of(xfrm));
        let m = self.zoom.then_inner(space.m).then_inner(frame.matrix());
        let Some(data) = el.path(ns::A, &["graphic", "graphicData"]) else {
            return;
        };
        if let Some(table) = data.child(ns::A, "tbl") {
            let list = table
                .child(ns::A, "tblPr")
                .and_then(|p| p.child(ns::A, "effectLst"));
            let effects = self.look.effects(list, None);
            if self.layers(&effects, false, "a table") {
                // The words of a table have no shadow and no reflection.
                self.wordless = true;
                self.layer(
                    &effects,
                    &m,
                    (&frame, 0.0),
                    &Stand::default(),
                    None,
                    |page| {
                        page.graphic(el, source, space);
                    },
                );
                self.wordless = false;
                self.layered = true;
                self.graphic(el, source, space);
                self.layered = false;
                return;
            }
            self.table(table, &m, source);
            return;
        }
        if let Some(chart) = data.child(ns::C, "chart") {
            let name = chart
                .attr_ns(ns::R, "id")
                .and_then(|id| self.deck.package.target(source.part, id));
            let part = name.and_then(|n| self.deck.part(&n).ok().inspect(|_| self.deck.forget(&n)));
            if let Some(part) = part {
                crate::chart::draw(self, &part, &m, frame.w, frame.h);
                return;
            }
        }
        if let Some(ids) = data.elements().find(|e| e.local() == "relIds")
            && !source.drawing
            && self.diagram(ids, source, &frame, space)
        {
            return;
        }
        // What a program left as a picture of its content.
        let mut picture = None;
        data.walk(&mut |e| {
            if picture.is_none() && e.local() == "pic" {
                picture = Some(e);
            }
        });
        if let Some(p) = picture {
            self.single(p, source, space);
            return;
        }
        let what = match data.attr("uri").unwrap_or_default() {
            u if u.contains("diagram") => "a SmartArt graphic",
            u if u.contains("ole") => "an embedded object",
            u if u.contains("chart") => "a chart of a newer kind",
            _ => "an object",
        };
        self.missing(&m, frame.w, frame.h, what);
    }

    /// A diagram (SmartArt), from the drawing the program that wrote the
    /// file made of it last. Says whether there is one.
    fn diagram(&mut self, ids: &Element, source: Source, frame: &Frame, space: Space2) -> bool {
        let package = self.deck.package;
        // What the diagram says names the drawing of it.
        let drawing = ids
            .attr_ns(ns::R, "dm")
            .and_then(|id| package.target(source.part, id))
            .and_then(|name| {
                let data = self.deck.part(&name).ok()?;
                self.deck.forget(&name);
                let mut id = None;
                data.walk(&mut |e| {
                    if e.local() == "dataModelExt" {
                        id = e.attr("relId").map(str::to_owned);
                    }
                });
                package.target(source.part, &id?)
            });
        let Some(name) = drawing else { return false };
        let Ok(part) = self.deck.part(&name) else {
            return false;
        };
        self.deck.forget(&name);
        let Some(tree) = part.elements().find(|e| e.local() == "spTree") else {
            return false;
        };
        let mut stands_in = false;
        tree.walk(&mut |e| {
            stands_in |= e.local() == "cNvPr" && e.attr("name") == Some("Kheru stand-in");
        });
        if stands_in {
            self.look.note(
                "a SmartArt graphic is drawn simply; PowerPoint lays it out anew when it opens the file",
            );
        }
        let inner = Space2 {
            m: space
                .m
                .then_inner(frame.matrix())
                .then_inner(Matrix::shift(-frame.x, -frame.y)),
            scale: space.scale,
            shift: (frame.x, frame.y),
        };
        let source = Source {
            part: &name,
            group_fill: None,
            drawing: true,
        };
        for shape in tree.elements() {
            let mut shape = shape.clone();
            on_slide(&mut shape, 0);
            // The text may have a room of its own.
            if let Some(text) = text_apart(&mut shape) {
                self.shape(&shape, source, inner, 1);
                self.shape(&text, source, inner, 1);
            } else {
                self.shape(&shape, source, inner, 1);
            }
        }
        true
    }

    /// The colour of a box in place of what is not drawn. Where shapes are
    /// watched it is one that stands out from everything behind it.
    fn not_drawn(&mut self) -> Rgba {
        match &mut self.watch {
            Some(watch) => {
                watch.missing = true;
                [255, 0, 255, 255]
            }
            None => [128, 128, 128, 70],
        }
    }

    /// A box in place of what is not drawn.
    pub fn missing(&mut self, m: &Matrix, w: f64, h: f64, what: &str) {
        self.look.note(format!("{what} is shown as a grey box"));
        let o = Outline::rect(0.0, 0.0, w, h);
        let grey = self.not_drawn();
        self.canvas.fill(&o, m, &Paint::Solid(grey));
    }

    fn table(&mut self, table: &Element, m: &Matrix, source: Source) {
        let widths: Vec<f64> = table
            .child(ns::A, "tblGrid")
            .into_iter()
            .flat_map(Element::elements)
            .take(1000)
            .map(|c| length(c, "w").unwrap_or(0.0).max(0.0))
            .collect();
        let rows: Vec<&Element> = table.children_named(ns::A, "tr").take(1000).collect();
        if widths.is_empty() || rows.is_empty() {
            return;
        }
        let props = table.child(ns::A, "tblPr");
        let on = |n: &str| props.and_then(|p| yes(p, n)).unwrap_or(false);
        let id = props
            .and_then(|p| p.child(ns::A, "tableStyleId"))
            .map(|e| e.text().trim().to_owned());
        let usual = MEDIUM_2.get_or_init(medium_2);
        // Without a style, lines that are not said anything about are there.
        let grid = match id.as_deref() {
            None | Some("{5940675A-B579-460E-94D1-54222C63F5DA}") => GRID.get_or_init(grid_line),
            Some(_) => &None,
        };
        let style: Option<Element> = id.as_deref().and_then(|id| {
            let listed = self
                .deck
                .table_styles
                .iter()
                .flat_map(Element::elements)
                .find(|s| s.attr("styleId") == Some(id));
            match listed {
                Some(s) => Some(s.clone()),
                None if id.eq_ignore_ascii_case("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}") => {
                    usual.clone()
                }
                // No style, and no style with a grid.
                None if id.eq_ignore_ascii_case("{2D5ABB26-0587-4C30-8999-92F81FD0307C}") => None,
                None if grid.is_some() => None,
                None => {
                    self.look
                        .note("a table style that is not in the file is left out");
                    None
                }
            }
        });
        let (count_r, count_c) = (rows.len(), widths.len());
        // The pieces of the style for a cell, the strongest first.
        let pieces = |r: usize, c: usize| -> Vec<&Element> {
            let Some(s) = &style else { return Vec::new() };
            let (first_r, last_r) = (on("firstRow"), on("lastRow"));
            let (first_c, last_c) = (on("firstCol"), on("lastCol"));
            let mut names = Vec::new();
            if first_r && r == 0 {
                names.push("firstRow");
            }
            if last_r && r + 1 == count_r {
                names.push("lastRow");
            }
            if first_c && c == 0 {
                names.push("firstCol");
            }
            if last_c && c + 1 == count_c {
                names.push("lastCol");
            }
            let head = first_r && r == 0 || last_r && r + 1 == count_r;
            if on("bandRow") && !head {
                let r = r - usize::from(first_r);
                names.push(if r.is_multiple_of(2) {
                    "band1H"
                } else {
                    "band2H"
                });
            }
            if on("bandCol") {
                let c = c.saturating_sub(usize::from(first_c));
                names.push(if c.is_multiple_of(2) {
                    "band1V"
                } else {
                    "band2V"
                });
            }
            names.push("wholeTbl");
            names
                .into_iter()
                .filter_map(|n| s.child(ns::A, n))
                .collect()
        };

        struct Cell<'e> {
            r: usize,
            c: usize,
            rows: usize,
            cols: usize,
            props: Option<&'e Element>,
            body: Option<&'e Element>,
            paras: Vec<Para>,
            tall: f64,
            insets: [f64; 4],
        }
        let mut heights: Vec<f64> = rows
            .iter()
            .map(|r| length(r, "h").unwrap_or(0.0).max(0.0))
            .collect();
        let mut cells: Vec<Cell> = Vec::new();
        // The places a cell from further up or left reaches over.
        let mut taken = vec![false; count_r * count_c];
        for (r, row) in rows.iter().enumerate() {
            for (c, tc) in row.children_named(ns::A, "tc").take(count_c).enumerate() {
                if self.deck.late() {
                    return;
                }
                if taken[r * count_c + c] {
                    continue;
                }
                if yes(tc, "hMerge") == Some(true) || yes(tc, "vMerge") == Some(true) {
                    continue;
                }
                let span = |n: &str, most: usize| {
                    tc.attr(n)
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(1)
                        .clamp(1, most)
                };
                let props = tc.child(ns::A, "tcPr");
                let inset = |n: &str, usual: f64| props.and_then(|p| length(p, n)).unwrap_or(usual);
                let insets = [
                    inset("marL", 7.2),
                    inset("marT", 3.6),
                    inset("marR", 7.2),
                    inset("marB", 3.6),
                ];
                let body = tc.child(ns::A, "txBody");
                let texts: Vec<&Element> = pieces(r, c)
                    .into_iter()
                    .filter_map(|p| p.child(ns::A, "tcTxStyle"))
                    .collect();
                let mut styles = Styles {
                    scale: 1.0,
                    part: source.part,
                    ..Styles::default()
                };
                let master = self.master.clone();
                styles.color = texts.iter().find_map(|t| self.look.color_in(t, None));
                let flag = |n: &str| texts.iter().find_map(|t| t.attr(n)).map(|v| v == "on");
                (styles.bold, styles.italic) = (flag("b"), flag("i"));
                styles
                    .own
                    .extend(body.and_then(|b| b.child(ns::A, "lstStyle")));
                let deck = self.deck;
                styles
                    .usual
                    .extend(deck.root.child(ns::P, "defaultTextStyle"));
                if let Some(m) = &master {
                    styles
                        .usual
                        .extend(m.path(ns::P, &["txStyles", "otherStyle"]));
                }
                let paras = body
                    .map(|b| self.paragraphs(b, &styles))
                    .unwrap_or_default();
                let free = taken[r * count_c + c..(r + 1) * count_c]
                    .iter()
                    .take_while(|t| !**t)
                    .count();
                let (rs, cs) = (span("rowSpan", count_r - r), span("gridSpan", free));
                for line in r..r + rs {
                    taken[line * count_c + c..line * count_c + c + cs].fill(true);
                }
                let w: f64 = widths[c..c + cs].iter().sum();
                let tall =
                    text::lay(&paras, Some((w - insets[0] - insets[2]).max(1.0)), 1.0, 0.0).height;
                if rs == 1 {
                    heights[r] = heights[r].max(tall + insets[1] + insets[3]);
                }
                cells.push(Cell {
                    r,
                    c,
                    rows: rs,
                    cols: cs,
                    props,
                    body,
                    paras,
                    tall,
                    insets,
                });
            }
        }
        for c in cells.iter().filter(|c| c.rows > 1) {
            let have: f64 = heights[c.r..c.r + c.rows].iter().sum();
            let need = c.tall + c.insets[1] + c.insets[3];
            if need > have {
                heights[c.r + c.rows - 1] += need - have;
            }
        }
        let starts = |sizes: &[f64]| -> Vec<f64> {
            let mut at = 0.0;
            let mut out = vec![0.0];
            for s in sizes {
                at += s;
                out.push(at);
            }
            out
        };
        let (xs, ys) = (starts(&widths), starts(&heights));
        let place = |c: &Cell| {
            let (x, y) = (xs[c.c], ys[c.r]);
            (x, y, xs[c.c + c.cols] - x, ys[c.r + c.rows] - y)
        };
        // Fills, then lines, then text, so that no cell hides its neighbour.
        for cell in &cells {
            let (x, y, w, h) = place(cell);
            let own = cell.props.and_then(fill_of);
            let styled = || {
                pieces(cell.r, cell.c).into_iter().find_map(|p| {
                    let s = p.child(ns::A, "tcStyle")?;
                    s.child(ns::A, "fill")
                        .and_then(fill_of)
                        .map(|f| self.look.fill(f, None))
                        .or_else(|| {
                            let r = s.child(ns::A, "fillRef")?;
                            let i = number(r, "idx")? as u32;
                            Some(self.look.style_fill(i, self.look.color_in(r, None)))
                        })
                })
            };
            let fill = match own {
                Some(f) => self.look.fill(f, None),
                None => styled().unwrap_or(Fill::None),
            };
            let frame = Frame {
                w,
                h,
                ..Frame::default()
            };
            let at = m.then_inner(Matrix::shift(x, y));
            self.fill(&Outline::rect(0.0, 0.0, w, h), &at, &fill, frame, source);
        }
        // Where cells meet, what the one above or on the left says counts:
        // the cells that need not draw their upper or left line.
        let mut said = HashSet::new();
        for cell in &cells {
            let says =
                |n: &str| grid.is_some() || cell.props.is_some_and(|p| p.child(ns::A, n).is_some());
            if says("lnB") {
                let below = cell.r + cell.rows;
                said.extend((cell.c..cell.c + cell.cols).map(|c| (below, c, true)));
            }
            if says("lnR") {
                let beside = cell.c + cell.cols;
                said.extend((cell.r..cell.r + cell.rows).map(|r| (r, beside, false)));
            }
        }
        for cell in &cells {
            let (x, y, w, h) = place(cell);
            let sides = [
                ("lnL", "left", "insideV", cell.c == 0, [(x, y), (x, y + h)]),
                (
                    "lnR",
                    "right",
                    "insideV",
                    cell.c + cell.cols == count_c,
                    [(x + w, y), (x + w, y + h)],
                ),
                ("lnT", "top", "insideH", cell.r == 0, [(x, y), (x + w, y)]),
                (
                    "lnB",
                    "bottom",
                    "insideH",
                    cell.r + cell.rows == count_r,
                    [(x, y + h), (x + w, y + h)],
                ),
                ("lnTlToBr", "", "", true, [(x, y), (x + w, y + h)]),
                ("lnBlToTr", "", "", true, [(x, y + h), (x + w, y)]),
            ];
            for (own, outer, inner, edge, [a, b]) in sides {
                if own == "lnT" && said.contains(&(cell.r, cell.c, true))
                    || own == "lnL" && said.contains(&(cell.r, cell.c, false))
                {
                    continue;
                }
                let line = match cell.props.and_then(|p| p.child(ns::A, own)) {
                    Some(l) => self.look.line(&[l], None),
                    None if grid.is_some() && !outer.is_empty() => {
                        let line = grid.as_ref().map(|l| self.look.line(&[l], None));
                        line.flatten()
                    }
                    None => pieces(cell.r, cell.c)
                        .into_iter()
                        .find_map(|p| {
                            let name = if edge || p.local() != "wholeTbl" {
                                outer
                            } else {
                                inner
                            };
                            let side = p.path(ns::A, &["tcStyle", "tcBdr", name])?;
                            if let Some(l) = side.child(ns::A, "ln") {
                                return Some(self.look.line(&[l], None));
                            }
                            let r = side.child(ns::A, "lnRef")?;
                            let i = number(r, "idx")? as u32;
                            Some(self.look.line(&[], Some((i, self.look.color_in(r, None)))))
                        })
                        .flatten(),
                };
                if let Some(line) = line {
                    let o = Outline(vec![Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
                    let frame = Frame::default();
                    if let Some(c) = self.canvas.cover(&o, m, Some(&line.pen)) {
                        self.cover(&c, m, &line.fill, frame, source);
                    }
                }
            }
        }
        for cell in &cells {
            if cell.body.is_none() {
                continue;
            }
            let (x, y, w, h) = place(cell);
            let [l, t, r, b] = cell.insets;
            let width = (w - l - r).max(1.0);
            if self.canvas.late() || self.wordless {
                return;
            }
            let laid = text::lay(&cell.paras, Some(width), 1.0, 0.0);
            self.tell_cut(&laid);
            let anchor = match cell.props.and_then(|p| p.attr("anchor")) {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            };
            if cell
                .props
                .and_then(|p| p.attr("vert"))
                .is_some_and(|v| v != "horz")
            {
                self.look.note("turned text in a table is drawn upright");
            }
            let whole = laid.draw(
                &mut self.canvas,
                m,
                &cell.paras,
                (x + l, y + t, width, h - t - b),
                anchor,
                (1, 0.0),
                false,
            );
            self.tell_missing(whole);
        }
    }

    /// A text style of a chart: what its `c:txPr` says, or the one around.
    pub fn chart_text(&self, props: &[&Element], size: f64) -> Span {
        let runs: Vec<&Element> = props
            .iter()
            .filter_map(|p| {
                p.child(ns::A, "p")?
                    .child(ns::A, "pPr")?
                    .child(ns::A, "defRPr")
            })
            .collect();
        let styles = Styles {
            scale: 1.0,
            ..Styles::default()
        };
        let chars = Chars {
            near: runs,
            far: Vec::new(),
            styles: &styles,
        };
        let sized = chars.near.iter().any(|r| r.attr("sz").is_some());
        let mut span = self.span("", None, &chars);
        if !sized {
            span.size = size;
        }
        span
    }

    /// Draws a fill or a line of a chart.
    pub fn chart_fill(&mut self, o: &Outline, m: &Matrix, fill: &Fill, w: f64, h: f64, part: &str) {
        if let Some(marks) = &mut self.marks {
            marks.push(Drawn {
                outline: o.clone(),
                m: *m,
                paint: MarkPaint::Fill(fill.clone(), w, h),
            });
            return;
        }
        let frame = Frame {
            w,
            h,
            ..Frame::default()
        };
        let source = Source {
            part,
            group_fill: None,
            drawing: false,
        };
        self.fill(o, m, fill, frame, source);
    }

    pub fn chart_line(&mut self, o: &Outline, m: &Matrix, line: &Line) {
        if let Some(marks) = &mut self.marks {
            marks.push(Drawn {
                outline: o.clone(),
                m: *m,
                paint: MarkPaint::Line(line.clone()),
            });
            return;
        }
        let source = Source {
            part: "",
            group_fill: None,
            drawing: false,
        };
        if let Some(c) = self.canvas.cover(o, m, Some(&line.pen)) {
            self.cover(&c, m, &line.fill, Frame::default(), source);
        }
    }
}

/// How many marks of a series get their effects one by one; more are taken
/// together.
const MAX_APART: usize = 60;

/// Something a chart draws.
pub struct Drawn {
    outline: Outline,
    m: Matrix,
    paint: MarkPaint,
}

enum MarkPaint {
    Fill(Fill, f64, f64),
    Line(Line),
}

impl Page<'_, '_> {
    /// Keeps the marks of a series from now on if it has effects.
    pub fn begin_marks(&mut self, props: Option<&Element>) {
        self.marks = props
            .is_some_and(|p| {
                ["effectLst", "sp3d"].iter().any(|n| {
                    p.child(ns::A, n)
                        .is_some_and(|e| e.elements().next().is_some())
                })
            })
            .then(Vec::new);
    }

    /// Draws what was kept, with these effects.
    pub fn end_marks(&mut self, props: Option<&Element>, m: &Matrix) {
        let (Some(marks), Some(props)) = (self.marks.take(), props) else {
            return;
        };
        let effects = self.look.effects(props.child(ns::A, "effectLst"), None);
        // Nothing in a chart is turned.
        let body = Solid::of(None, props.child(ns::A, "sp3d"), &self.look);
        let stand = Stand { body, words: None };
        let draw = |page: &mut Self, marks: &[Drawn]| {
            for mark in marks {
                match &mark.paint {
                    MarkPaint::Fill(fill, w, h) => {
                        page.chart_fill(&mark.outline, &mark.m, fill, *w, *h, "");
                    }
                    MarkPaint::Line(line) => page.chart_line(&mark.outline, &mark.m, line),
                }
            }
        };
        if !self.layers(&effects, stand != Stand::default(), "a chart") {
            return draw(self, &marks);
        }
        // A bar and the line around it belong together.
        let fills = |m: &Drawn| matches!(m.paint, MarkPaint::Fill(..));
        let alone = marks.iter().filter(|m| fills(m)).count() <= MAX_APART;
        for one in marks.chunk_by(|_, next| !(alone && fills(next))) {
            let frame = Frame::default();
            // The lines between slices lie over their edges.
            let solid = stand != Stand::default() && one.iter().any(fills);
            let (body, lines) = one.split_at(if solid { 1 } else { one.len() });
            self.layer(&effects, m, (&frame, 0.0), &stand, None, |page| {
                if page.only != Some(Only::Words) {
                    draw(page, body);
                }
            });
            draw(self, lines);
        }
    }
}

/// The character styles of a level.
struct Chars<'e> {
    near: Vec<&'e Element>,
    far: Vec<&'e Element>,
    styles: &'e Styles<'e>,
}

impl Space2 {
    /// Where a frame of this group lies on the slide, before the group is
    /// turned.
    fn place(&self, f: Frame) -> Frame {
        // What stands more upright than level is stretched the other way
        // round, about its middle: so PowerPoint does it.
        let upright = (45.0..135.0).contains(&f.turn.rem_euclid(180.0));
        let (sx, sy) = self.scale;
        let (w, h) = if upright {
            (f.w * sy, f.h * sx)
        } else {
            (f.w * sx, f.h * sy)
        };
        Frame {
            x: self.shift.0 + (f.x + f.w / 2.0) * sx - w / 2.0,
            y: self.shift.1 + (f.y + f.h / 2.0) * sy - h / 2.0,
            w,
            h,
            ..f
        }
    }
}

impl Frame {
    /// From the points of the shape to those of the slide.
    fn matrix(&self) -> Matrix {
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let flip = |on: bool| if on { -1.0 } else { 1.0 };
        Matrix::shift(self.x, self.y)
            .then_inner(Matrix::turn(self.turn, cx, cy))
            .then_inner(Matrix::shift(cx, cy))
            .then_inner(Matrix::scale(flip(self.flip_h), flip(self.flip_v)))
            .then_inner(Matrix::shift(-cx, -cy))
    }

    /// The same for text, which is not mirrored.
    fn upright(&self) -> Matrix {
        let turn = self.turn + if self.flip_v { 180.0 } else { 0.0 };
        Matrix::shift(self.x, self.y).then_inner(Matrix::turn(turn, self.w / 2.0, self.h / 2.0))
    }
}

/// The room for text in a preset shape: x, y, width and height.
fn text_frame(name: &str, adjust: &[(String, f64)], w: f64, h: f64) -> (f64, f64, f64, f64) {
    let handle = |n: &str| adjust.iter().find(|(a, _)| a == n).map(|a| a.1);
    let r = kheru_ooxml::rooms::room(name, &handle, w, h);
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// What list styles say about a level.
fn of_level<'e>(list: &[&'e Element], level: usize) -> Vec<&'e Element> {
    list.iter()
        .flat_map(|s| {
            [LEVELS[level], "defPPr"]
                .into_iter()
                .filter_map(|n| s.child(ns::A, n))
        })
        .collect()
}

/// Makes elements of the drawing of a diagram the same as those of a slide:
/// they differ only in their namespace.
fn on_slide(e: &mut Element, depth: usize) {
    if e.ns.as_ref() == DRAWN {
        e.ns = ns::P.into();
    }
    if depth < 100 {
        for child in e.elements_mut() {
            on_slide(child, depth + 1);
        }
    }
}

/// The text of a shape of a diagram, if it has a place of its own.
fn text_apart(shape: &mut Element) -> Option<Element> {
    let place = shape.child(ns::P, "txXfrm")?.clone();
    let same = |n: &str, a: &str| {
        let of = |x: &Element| x.child(ns::A, n).and_then(|e| length(e, a));
        shape
            .path(ns::P, &["spPr"])
            .and_then(|p| p.child(ns::A, "xfrm"))
            .is_some_and(|x| of(x) == of(&place))
    };
    // Its turn comes on top of that of the shape: diagrams turn the text
    // back that stands in a turned shape. Known from files, not measured.
    let turn = |x: &Element| number(x, "rot").unwrap_or(0.0);
    let of_shape = shape
        .path(ns::P, &["spPr"])
        .and_then(|p| p.child(ns::A, "xfrm"))
        .map_or(0.0, turn);
    let of_text = turn(&place);
    if of_text == 0.0
        && same("off", "x")
        && same("off", "y")
        && same("ext", "cx")
        && same("ext", "cy")
    {
        return None;
    }
    let mut text = shape.clone();
    shape
        .children
        .retain(|n| !matches!(n, kheru_ooxml::xml::Node::Element(e) if e.is(ns::P, "txBody")));
    let mut xfrm = place;
    xfrm.ns = ns::A.into();
    xfrm.name = "a:xfrm".into();
    let turned = (of_shape + of_text).rem_euclid(21_600_000.0);
    xfrm.set_attr("rot", format!("{turned:.0}"));
    let mut props = Element::new("p:spPr", ns::P);
    props.children = vec![
        kheru_ooxml::xml::Node::Element(xfrm),
        kheru_ooxml::xml::Node::Element(Element::new("a:noFill", ns::A)),
    ];
    let mut line = Element::new("a:ln", ns::A);
    line.children
        .push(kheru_ooxml::xml::Node::Element(Element::new(
            "a:noFill",
            ns::A,
        )));
    props.children.push(kheru_ooxml::xml::Node::Element(line));
    *text.child_mut(ns::P, "spPr")? = props;
    Some(text)
}

/// A place, a direction and a length.
type Tip = ((f64, f64), (f64, f64), f64);

/// The first or last point of an open outline, and the direction in which
/// the line arrives there, and how far the point before it is.
fn direction(o: &Outline, first: bool) -> Option<Tip> {
    // All points in order, controls included.
    let mut points: Vec<(f64, f64)> = Vec::new();
    for s in &o.0 {
        match *s {
            Step::Move(x, y) | Step::Line(x, y) => points.push((x, y)),
            Step::Quad(a, b, x, y) => points.extend([(a, b), (x, y)]),
            Step::Cubic(a, b, c, d, x, y) => points.extend([(a, b), (c, d), (x, y)]),
            Step::Close => {}
        }
    }
    if !first {
        points.reverse();
    }
    let tip = *points.first()?;
    let from = points
        .iter()
        .find(|p| (p.0 - tip.0).hypot(p.1 - tip.1) > 1.0e-6)?;
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let len = dx.hypot(dy);
    Some((tip, (dx / len, dy / len), len))
}

/// Takes a piece off the start or end of a line, so that it does not show
/// beside the point of its arrow.
fn shorten(o: &mut Outline, first: bool, dir: (f64, f64), by: f64) {
    let moved = |x: f64, y: f64| (x - dir.0 * by, y - dir.1 * by);
    if first {
        if let Some(Step::Move(x, y)) = o.0.first_mut() {
            (*x, *y) = moved(*x, *y);
        }
        return;
    }
    if let Some(Step::Line(x, y) | Step::Quad(.., x, y) | Step::Cubic(.., x, y)) = o.0.last_mut() {
        (*x, *y) = moved(*x, *y);
    }
}

/// A mark of a list whose font holds signs instead of letters.
pub fn symbol(text: &str, font: &str) -> String {
    let font = font.to_ascii_lowercase();
    let first = text.chars().next().unwrap_or('•');
    // Such fonts are also addressed in a range of their own.
    let low = match u32::from(first) {
        c @ 0xF000..=0xF0FF => char::from_u32(c - 0xF000).unwrap_or(first),
        _ => first,
    };
    let sign = if font.starts_with("wingdings") {
        match low {
            'n' | '§' | 'o' | 'q' | 'r' | 'p' => '■',
            'l' | '¡' | 'm' => '●',
            'Ø' | 'à' | 'è' | 'Ü' | 'ð' => '►',
            'u' | 'v' | 'w' => '◊',
            _ => '•',
        }
    } else if font.starts_with("symbol") {
        '•'
    } else {
        return text.chars().take(4).collect();
    };
    sign.to_string()
}

/// A number as a list shows it.
fn numeral(n: u32, scheme: &str) -> String {
    let letters = |upper: bool| {
        // a to z, then aa to zz.
        let n = n.max(1) - 1;
        let c = char::from(b'a' + (n % 26) as u8);
        let s = c.to_string().repeat((n / 26 + 1).min(20) as usize);
        if upper { s.to_uppercase() } else { s }
    };
    let roman = |upper: bool| {
        let mut left = n.min(3999);
        let mut out = String::new();
        for (v, s) in [
            (1000, "m"),
            (900, "cm"),
            (500, "d"),
            (400, "cd"),
            (100, "c"),
            (90, "xc"),
            (50, "l"),
            (40, "xl"),
            (10, "x"),
            (9, "ix"),
            (5, "v"),
            (4, "iv"),
            (1, "i"),
        ] {
            while left >= v {
                out.push_str(s);
                left -= v;
            }
        }
        if upper { out.to_uppercase() } else { out }
    };
    let body = if scheme.starts_with("alphaLc") {
        letters(false)
    } else if scheme.starts_with("alphaUc") {
        letters(true)
    } else if scheme.starts_with("romanLc") {
        roman(false)
    } else if scheme.starts_with("romanUc") {
        roman(true)
    } else {
        n.to_string()
    };
    if scheme.ends_with("ParenBoth") {
        format!("({body})")
    } else if scheme.ends_with("ParenR") {
        format!("{body})")
    } else if scheme.ends_with("Plain") {
        body
    } else {
        format!("{body}.")
    }
}

/// The style PowerPoint gives new tables; files name it without holding it.
static MEDIUM_2: std::sync::OnceLock<Option<Element>> = std::sync::OnceLock::new();
/// The namespace of the drawings of diagrams.
const DRAWN: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";

static GRID: std::sync::OnceLock<Option<Element>> = std::sync::OnceLock::new();

/// The line PowerPoint draws around the cells of a table without a style.
fn grid_line() -> Option<Element> {
    let xml = format!(
        r#"<a:ln xmlns:a="{}" w="12700"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:ln>"#,
        ns::A
    );
    kheru_ooxml::xml::parse(xml.as_bytes(), &kheru_ooxml::Limits::default()).ok()
}

fn medium_2() -> Option<Element> {
    let line = |n: &str, w: u32| {
        format!(
            r#"<a:{n}><a:ln w="{w}"><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></a:ln></a:{n}>"#
        )
    };
    let all: String = ["left", "right", "top", "bottom", "insideH", "insideV"]
        .map(|n| line(n, 12_700))
        .concat();
    let fill = |tint: &str| {
        format!(
            r#"<a:fill><a:solidFill><a:schemeClr val="accent1">{tint}</a:schemeClr></a:solidFill></a:fill>"#
        )
    };
    let head = |n: &str, edge: &str| {
        format!(
            r#"<a:{n}><a:tcTxStyle b="on"><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:tcBdr>{edge}</a:tcBdr>{}</a:tcStyle></a:{n}>"#,
            fill("")
        )
    };
    let band = |n: &str| {
        format!(
            "<a:{n}><a:tcStyle><a:tcBdr/>{}</a:tcStyle></a:{n}>",
            fill(r#"<a:tint val="40000"/>"#)
        )
    };
    let xml = format!(
        r#"<a:tblStyle xmlns:a="{}"><a:wholeTbl><a:tcTxStyle><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr>{all}</a:tcBdr>{}</a:tcStyle></a:wholeTbl>{}{}{}{}{}{}</a:tblStyle>"#,
        ns::A,
        fill(r#"<a:tint val="20000"/>"#),
        band("band1H"),
        band("band1V"),
        head("lastCol", ""),
        head("firstCol", ""),
        head("lastRow", &line("top", 38_100)),
        head("firstRow", &line("bottom", 38_100)),
    );
    kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).ok()
}

/// The writing a character belongs to, as themes name it, if it has
/// typefaces of its own, and whether it is one of the complex ones.
fn script_of(c: char) -> Option<(&'static str, bool)> {
    Some(match c {
        '\u{590}'..='\u{5FF}' | '\u{FB1D}'..='\u{FB4F}' => ("Hebr", true),
        '\u{600}'..='\u{6FF}'
        | '\u{750}'..='\u{77F}'
        | '\u{8A0}'..='\u{8FF}'
        | '\u{FB50}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFE}' => ("Arab", true),
        '\u{900}'..='\u{97F}' => ("Deva", true),
        '\u{980}'..='\u{9FF}' => ("Beng", true),
        '\u{E00}'..='\u{E7F}' => ("Thai", true),
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7AF}' => {
            ("Hang", false)
        }
        '\u{3040}'..='\u{30FF}' => ("Jpan", false),
        '\u{2E80}'..='\u{303F}'
        | '\u{3400}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FF00}'..='\u{FFEF}'
        | '\u{20000}'..='\u{3FFFF}' => ("Hans", false),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_turn_within_a_group_that_is_stretched() {
        let space = Space2 {
            m: Matrix::ONE,
            scale: (2.0, 1.0),
            shift: (100.0, 0.0),
        };
        let place = |turn: f64| {
            let f = space.place(Frame {
                x: 80.0,
                y: 20.0,
                w: 60.0,
                h: 30.0,
                turn,
                ..Frame::default()
            });
            (f.x, f.y, f.w, f.h)
        };
        // As seen in PowerPoint.
        for turn in [0.0, 40.0, 135.0, 180.0, 315.0] {
            assert_eq!(place(turn), (260.0, 20.0, 120.0, 30.0), "{turn}");
        }
        for turn in [45.0, 90.0, 130.0, 270.0, -90.0] {
            assert_eq!(place(turn), (290.0, 5.0, 60.0, 60.0), "{turn}");
        }
    }

    #[test]
    fn lists_are_numbered() {
        assert_eq!(numeral(28, "alphaLcPeriod"), "bb.");
        assert_eq!(numeral(14, "romanUcParenBoth"), "(XIV)");
        assert_eq!(numeral(3, "arabicParenR"), "3)");
        assert_eq!(numeral(0, "alphaUcPlain"), "A");
    }

    #[test]
    fn signs_of_symbol_fonts_are_known() {
        assert_eq!(symbol("\u{F0A7}", "Wingdings"), "■");
        assert_eq!(symbol("–", "Arial"), "–");
        assert!(medium_2().is_some());
    }

    #[test]
    fn lines_know_where_they_point() {
        let o = Outline(vec![Step::Move(0.0, 0.0), Step::Line(10.0, 0.0)]);
        assert_eq!(direction(&o, true).unwrap().1, (-1.0, 0.0));
        assert_eq!(
            direction(&o, false).unwrap(),
            ((10.0, 0.0), (1.0, 0.0), 10.0)
        );
        let dot = Outline(vec![Step::Move(1.0, 1.0), Step::Line(1.0, 1.0)]);
        assert!(direction(&dot, true).is_none());
    }
}
