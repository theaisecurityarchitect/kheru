//! A slide: what the master, the layout and the slide itself put on it, in
//! that order.

mod net;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use kheru_ooxml::ns::{self, rel};
use kheru_ooxml::theme::Theme;
use kheru_ooxml::{Element, Package};

pub use net::Net;
use net::{Own, Parts};

use crate::Limits;
use crate::behind::{Mark, MarkKind};
use crate::canvas::{Canvas, Change, Matrix, Outline, Paint, Rgba, Step};
use crate::custom;
use crate::fonts;
use crate::math;
use crate::pixels::Pixels;
use crate::preset::{self, Part};
use crate::solid::Solid;
use crate::style::{
    Effects, EndKind, Fill, Lean, Line, Look, Mirror, Soft, fill_of, length, number, share, yes,
};
use crate::text::{
    self, Align, Anchor, Board, Face, Fancy, Ink, Kept, OBJECT, Para, RowAt, Space, Span, Upright,
};

/// The longer side of an SVG of the file when it is drawn, in pixels.
const SVG_SIDE: usize = 2000;
/// How deep groups may lie in each other.
const MAX_DEPTH: usize = 32;
/// What marks a piece of text whose place is asked for: its number.
pub const GAP: &str = "kheruGap";
/// The most steps of the outlines of all formulas of a slide.
const MAX_FORMULAS: usize = 2_000_000;

/// A presentation that was read.
pub struct Deck<'a> {
    pub package: &'a Package,
    pub limits: &'a Limits,
    pub slides: Vec<String>,
    /// The size of the slides in points.
    pub size: (f64, f64),
    /// The main part and its name.
    root: Element,
    main: String,
    table_styles: Option<Element>,
    parts: std::cell::RefCell<HashMap<String, Rc<Element>>>,
    pictures: std::cell::RefCell<Pictures>,
    /// How large ink is and how far its lines reach beyond its points.
    inks: std::cell::RefCell<HashMap<String, Option<InkSize>>>,
    /// The mean colours of pictures that fill letters, and how many pixels
    /// may still be looked at for them.
    letters: std::cell::RefCell<HashMap<String, Option<[u8; 3]>>>,
    letter_pixels: std::cell::Cell<u64>,
    pub deadline: std::cell::Cell<Instant>,
    /// Where the marked pieces of text stand, if anybody asked for it.
    pub gaps: Option<text::Gaps>,
}

#[derive(Clone, Copy)]
struct InkSize {
    size: (f64, f64),
    edge: f64,
}

#[derive(Default)]
struct Pictures {
    /// Pictures that were read, or why they cannot be shown.
    known: HashMap<String, Result<Rc<Pixels>, &'static str>>,
    /// How many pixels are kept.
    kept: u64,
}

impl Pictures {
    /// Keeps a picture, but no more than so many pixels of all.
    fn keep(&mut self, name: String, found: Result<Rc<Pixels>, &'static str>, most: u64) {
        if let Ok(p) = &found {
            // Smaller ones may be made of it, a third of it together.
            let size = (p.width * p.height) as u64 * 4 / 3;
            if self.kept + size > most {
                // Those that were read before are read again if need be.
                self.known.retain(|_, p| p.is_err());
                self.kept = 0;
            }
            self.kept += size;
        }
        self.known.insert(name, found);
    }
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

/// How many things with effects may lie in each other.
const MAX_LAYERS: usize = 3;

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
    /// Of the body, what is within its line, or this.
    Fill,
    Line,
}

/// How a shape and its words stand in space.
#[derive(Debug, Clone, PartialEq, Default)]
struct Stand {
    /// Whether it is a group.
    group: bool,
    body: Option<Solid>,
    words: Option<Solid>,
    /// Whether there are shapes with shadows in a group, and some that stand
    /// in space: its mirror image leaves out the shadows, and what stands
    /// in space gets none of it.
    shadows: bool,
    solids: bool,
}

/// What is left out when a group is drawn for its effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Skip {
    Shadows,
    Solids,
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
    /// Whether the thing that is drawn next is being drawn by itself, to be
    /// laid over the rest: then its own effects wait.
    alone: bool,
    /// How many things that are drawn by themselves are around.
    layers: usize,
    /// Whether text is left out, as in the shadow of a table.
    wordless: bool,
    /// Whether only the words of a shape are drawn, or only what is not
    /// words, because it stands in space.
    only: Option<Only>,
    skip: Option<Skip>,
    /// The marks of a series of a chart that has effects, kept until it is
    /// complete.
    pub marks: Option<Vec<Drawn>>,
    /// The part of the chart that is being drawn.
    chart: String,
    /// The parts of the layout and of the master.
    above: [String; 2],
    /// Pictures that mark lists in what is behind slides, by the element
    /// that names them.
    dots: std::cell::RefCell<HashMap<usize, Option<Rc<Pixels>>>>,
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
            main,
            table_styles,
            parts: Default::default(),
            pictures: Default::default(),
            inks: Default::default(),
            letters: Default::default(),
            letter_pixels: std::cell::Cell::new(crate::MAX_LETTER_PIXELS),
            deadline: std::cell::Cell::new(Instant::now() + limits.max_time),
            gaps: None,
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
                let ink = crate::ink::read(&root).map_err(|_| kind)?;
                let mut pixels = self.own_svg(&ink.svg).map_err(|_| kind)?;
                let own = InkSize {
                    size: ink.size,
                    edge: ink.edge,
                };
                self.inks.borrow_mut().insert(name.to_owned(), Some(own));
                if ink.cut {
                    pixels.notes.push("the last lines of very much ink");
                }
                return Ok(pixels);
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
        all.keep(name.to_owned(), found.clone(), self.limits.max_pixels_kept);
        found
    }

    /// A picture of the file in changed colours. They are changed before
    /// anything is made smaller or smoother: otherwise a colour that is
    /// exchanged would stay at every edge, mixed with its neighbour.
    fn recolored(
        &self,
        name: &str,
        shown: u64,
        changes: &[Change],
    ) -> Result<Rc<Pixels>, &'static str> {
        let own = self.picture(name, shown)?;
        if changes.is_empty() {
            return Ok(own);
        }
        // No part has a name with a line break in it.
        let key = format!("{name}\n{changes:?}");
        if let Some(p) = self.pictures.borrow().known.get(&key) {
            return p.clone();
        }
        let found =
            Ok(Rc::new(own.recolored(|c| {
                changes.iter().fold(c, |c, change| change.of(c))
            })));
        let most = self.limits.max_pixels_kept;
        self.pictures.borrow_mut().keep(key, found.clone(), most);
        found
    }

    /// A metafile of Windows, drawn by way of an SVG.
    fn metafile(&self, data: &[u8]) -> Result<Pixels, String> {
        let drawing = crate::metafile::to_svg(data, Some(self.deadline.get()))?;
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

/// A way in whole pixels, no longer than any picture is wide.
fn pixels(v: f64) -> i64 {
    v.round().clamp(-1.0e9, 1.0e9) as i64
}

/// The effects of something, as a list or as a net.
fn effects_in(props: &Element) -> Option<&Element> {
    props
        .elements()
        .find(|e| &*e.ns == ns::A && matches!(e.local(), "effectLst" | "effectDag"))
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
            alone: false,
            layers: 0,
            wordless: false,
            only: None,
            skip: None,
            marks: None,
            chart: String::new(),
            above: [layout_name.to_owned(), master_name.clone()],
            dots: Default::default(),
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
            page.look
                .note("a shape with too many points or too large a one is missing");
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
        let Some(xfrm) = el.elements().find(|e| e.local() == "xfrm") else {
            return false;
        };
        if !self.count() {
            return true;
        }
        let part = self.deck.package.get(&name);
        if !part.is_some_and(|p| crate::ink::is_one(&p.data)) {
            return false;
        }
        // Its size is known from when it was read as a picture.
        let shown = (self.canvas.width * self.canvas.height) as u64;
        if self.deck.picture(&name, shown).is_err() {
            return false;
        }
        let Some(ink) = self.deck.inks.borrow().get(&name).copied().flatten() else {
            return false;
        };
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
        let mut effects = self.look.effects(effects_in(props), None);
        if self.skip == Some(Skip::Shadows) {
            effects.soft.retain(|s| s.grow > 0.0);
        }
        if self.layers(&effects, false, "a group") {
            let mut stand = Stand {
                group: true,
                ..Stand::default()
            };
            el.walk(&mut |e| match e.local() {
                "outerShdw" | "prstShdw" | "effectRef" => stand.shadows |= effects.mirror.is_some(),
                "scene3d" | "sp3d" => stand.solids |= !effects.soft.is_empty(),
                _ => {}
            });
            let m = self.zoom.then_inner(space.m).then_inner(frame.matrix());
            return self.layer(&effects, &m, (&frame, 0.0), &stand, None, &|page| {
                page.group(el, source, space, depth);
            });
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
        let mut behind = None;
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
            behind = Some(std::mem::replace(&mut fill, picture)).filter(|f| *f != Fill::None);
        } else if el.local() == "cxnSp" {
            fill = Fill::None;
        }
        let lines: Vec<&Element> = props.iter().filter_map(|p| p.child(ns::A, "ln")).collect();
        let mut line = self.look.line(&lines, styled(&self.look, "lnRef"));
        match self.only {
            Some(Only::Fill) => line = None,
            Some(Only::Line) => (fill, behind) = (Fill::None, None),
            _ => {}
        }
        let effects = self.look.effects(
            props.iter().find_map(|p| effects_in(p)),
            styled(&self.look, "effectRef"),
        );
        let mut effects = if self.bare {
            Effects::default()
        } else {
            effects
        };
        if self.skip == Some(Skip::Shadows) {
            effects.soft.retain(|s| s.grow > 0.0);
        }
        let ends = fill == Fill::None
            && line
                .as_ref()
                .is_some_and(|l| l.head.is_some() || l.tail.is_some());
        // Nor is the shadow of a picture seen between it and its fill.
        // What changes all of a shape needs all of it.
        let changed = effects.blur > 0.0 || effects.over.is_some() || effects.net.is_some();
        let whole = ends || behind.is_some() || changed;
        let some =
            changed || !effects.soft.is_empty() || behind.is_some() && !effects.inner.is_empty();
        let apart = if whole && some {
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
        let stand = Stand {
            body,
            words,
            ..Stand::default()
        };
        let stands = stand != Stand::default();
        if stands && self.skip == Some(Skip::Solids) {
            return;
        }
        if self.layers(&apart, stand != Stand::default(), "a shape") {
            self.bare = whole;
            // The outline reaches out of the shape by half its width.
            let rim = line.as_ref().map_or(0.0, |l| l.pen.width / 2.0);
            let center = self.camera.as_ref().map(|c| c.1);
            // Words on a shape that is filled have no part in a net.
            let words = effects.net.is_some() && fill != Fill::None && self.only.is_none();
            if words {
                self.only = Some(Only::Body);
            }
            self.layer(&apart, &m, (&frame, rim), &stand, center, &|page| {
                page.single(el, source, space);
            });
            self.bare = false;
            if words {
                (self.only, self.alone) = (Some(Only::Words), true);
                self.single(el, source, space);
                (self.only, self.alone) = (None, false);
            }
            return;
        }

        if let Some(fill) = behind.filter(|_| self.only != Some(Only::Words)) {
            self.parts(&parts, &m, &fill, None, &Effects::default(), frame, source);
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
        if self.only.is_some_and(|o| o != Only::Words) {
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
        if std::mem::take(&mut self.alone) || (*effects == Effects::default() && !stands) {
            return false;
        }
        // Each level is drawn several times, for every one around it.
        if self.layers >= MAX_LAYERS {
            self.look.note(format!(
                "the effects of {what} that lies in several others with effects are not drawn"
            ));
            return false;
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
        draw: &dyn Fn(&mut Self),
    ) {
        if self.canvas.late() {
            return;
        }
        // Where shapes are watched, what is drawn here is not what is seen.
        let watch = self.watch.take();
        let below = std::mem::take(&mut self.canvas.data);
        let (shapes, part) = (self.shapes, self.only);
        self.layers += 1;
        let alone = |page: &mut Self, only: Option<Only>| {
            let [black, white] = [0u8, 255].map(|ground| {
                page.canvas.data = vec![ground; below.len()];
                (page.only, page.alone, page.shapes) = (only, true, shapes);
                draw(page);
                page.alone = false;
                std::mem::take(&mut page.canvas.data)
            });
            page.only = part;
            crate::canvas::Layer::between(&black, &white, page.canvas.width)
        };
        let layer = if stand.body.is_none() && stand.words.is_none() {
            alone(self, part)
        } else {
            let center = center.unwrap_or_else(|| m.apply(frame.w / 2.0, frame.h / 2.0));
            let (body, words) = (
                alone(self, Some(Only::Body)),
                (part != Some(Only::Body))
                    .then(|| alone(self, Some(Only::Words)))
                    .flatten(),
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
        // The same once more without what has no part in an effect.
        let mut other = |wanted: bool, skip: Skip| {
            let around = self.skip;
            if !wanted || around.is_some() {
                return None;
            }
            self.skip = Some(skip);
            let drawn = alone(self, part);
            self.skip = around;
            Some(drawn)
        };
        let lit = other(stand.solids, Skip::Solids);
        let mirrored = other(stand.shadows, Skip::Shadows);
        let place = Place {
            m: *m,
            frame: [-rim, -rim, frame.w + 2.0 * rim, frame.h + 2.0 * rim],
            foot: None,
        };
        let woven = effects.net.as_ref().map(|net| {
            // A group has no fill and no line, only what lies in it.
            let mut own = |own, only| {
                let wanted = net.needs(own) && !stand.group;
                wanted.then(|| alone(self, Some(only))).flatten()
            };
            let parts = Parts {
                fill: own(Own::Fill, Only::Fill),
                line: own(Own::Line, Only::Line),
                children: layer.clone().filter(|_| stand.group),
                all: layer.clone(),
            };
            self.woven(net, &parts, &place)
        });
        self.layers -= 1;
        let ground = watch.as_ref().map(|_| below.clone());
        self.canvas.data = below;
        if let Some(woven) = woven {
            if let Some(woven) = woven {
                self.canvas.lay(&woven);
            }
        } else if let Some(layer) = layer {
            match &lit {
                Some(Some(flat)) => self.shadows(flat, effects, &place),
                Some(None) => {}
                None => self.shadows(&layer, effects, &place),
            }
            let layer = self.worn(layer, effects, &place);
            match mirrored {
                Some(Some(plain)) => {
                    let plain = self.worn(plain, effects, &place);
                    self.mirror(&plain, effects, &place);
                }
                Some(None) => {}
                None => self.mirror(&layer, effects, &place),
            }
            if !self.wordless {
                self.canvas.lay(&layer);
            }
        }
        let (Some(watch), Some(ground)) = (watch, ground) else {
            return;
        };
        // What there is to remember is seen when it is drawn in place.
        let seen = std::mem::replace(&mut self.canvas.data, ground.clone());
        self.watch = Some(watch);
        (self.alone, self.shapes) = (true, shapes);
        draw(self);
        self.alone = false;
        if self.watch.as_ref().is_some_and(|w| w.before_text.is_some()) {
            // The same without its words, so that these can be told from it.
            let watch = self.watch.take();
            self.canvas.data = ground;
            self.only = Some(Only::Body);
            self.layer(effects, m, (frame, rim), stand, center, draw);
            self.only = part;
            self.watch = watch;
            if let Some(watch) = &mut self.watch {
                watch.before_text = Some(std::mem::take(&mut self.canvas.data));
            }
        }
        self.canvas.data = seen;
    }

    /// Where a shadow or a mirror image of something lands: from pixel to
    /// pixel.
    fn landing(&self, lean: &Lean, (dx, dy): (f64, f64), place: &Place) -> Matrix {
        let pressed = Matrix([
            lean.scale.0,
            lean.skew.1,
            lean.skew.0,
            lean.scale.1,
            0.0,
            0.0,
        ]);
        let z = self.zoom.0;
        let [x, y, w, h] = place.frame;
        let about = |x: f64, y: f64, dx: f64, dy: f64| {
            Matrix::shift(x + dx, y + dy)
                .then_inner(pressed)
                .then_inner(Matrix::shift(-x, -y))
        };
        if lean.turns
            && let Some(back) = place.m.inverse()
        {
            let by = (place.m.size() / self.zoom.size()).max(1e-9);
            let (x, y) = (x + w * lean.at.0, y + h * lean.at.1);
            let inner = about(x, y, dx / by, dy / by);
            return place.m.then_inner(inner).then_inner(back);
        }
        let [l, t, r, b] = place.bounds();
        let (x, y) = (l + (r - l) * lean.at.0, t + (b - t) * lean.at.1);
        about(x, y, dx * z[0], dy * z[3])
    }

    /// Draws something that was drawn by itself: its shadows, its mirror
    /// image and then itself.
    fn cast(&mut self, layer: crate::canvas::Layer, effects: &Effects, place: &Place) {
        self.shadows(&layer, effects, place);
        let layer = self.worn(layer, effects, place);
        self.mirror(&layer, effects, place);
        if !self.wordless {
            self.canvas.lay(&layer);
        }
    }

    /// The shadows and the glow around something.
    fn shadows(&mut self, layer: &crate::canvas::Layer, effects: &Effects, place: &Place) {
        let place = place.or_that_of(layer);
        for soft in &effects.soft {
            if self.canvas.late() {
                return;
            }
            if let Some(cover) = self.shadow(layer, soft, &place) {
                self.canvas
                    .paint(&cover, &Paint::Solid(soft.color), &Matrix::ONE);
            }
        }
    }

    /// Where one of them is seen.
    fn shadow(
        &self,
        layer: &crate::canvas::Layer,
        soft: &Soft,
        place: &Place,
    ) -> Option<crate::canvas::Cover> {
        let size = self.zoom.size();
        let sheet = (self.canvas.width, self.canvas.height);
        let blur = (soft.blur + soft.grow * 2.0) * size;
        let to = self.landing(&soft.lean, (soft.dx, soft.dy), place);
        let mut cover = if soft.lean.is_plain() {
            let mut c = layer.cover().blurred(blur);
            c.left = c.left.saturating_add(pixels(to.0[4]));
            c.top = c.top.saturating_add(pixels(to.0[5]));
            c
        } else {
            let put = layer.put(&to, sheet, blur * 2.0)?;
            put.cover().blurred(blur)
        };
        if soft.grow > 0.0 {
            // A glow is still strong some way from the edge.
            for a in &mut cover.alpha {
                *a = a.saturating_mul(4);
            }
        }
        Some(cover)
    }

    /// What effects make of something itself: shadows that fall into it, and
    /// soft edges.
    fn worn(
        &self,
        mut layer: crate::canvas::Layer,
        effects: &Effects,
        place: &Place,
    ) -> crate::canvas::Layer {
        let size = self.zoom.size();
        let place = place.or_that_of(&layer);
        for soft in &effects.inner {
            let hole = self.hole(&layer, soft, &place);
            let all = crate::canvas::Cover {
                alpha: vec![255; layer.cover().alpha.len()],
                ..*layer.cover()
            };
            layer = layer.stained(&all.without(&hole), soft.color);
        }
        if let Some((color, blend)) = effects.over {
            layer = layer.tinted(color, blend);
        }
        if effects.blur > 0.0 {
            layer = layer.blurred(effects.blur * size);
        }
        if effects.edge > 0.0 {
            let cover = layer.cover().softened(effects.edge * size);
            layer = layer.within(&cover);
        }
        layer
    }

    /// What a shadow that falls into something leaves free.
    fn hole(
        &self,
        layer: &crate::canvas::Layer,
        soft: &Soft,
        place: &Place,
    ) -> crate::canvas::Cover {
        let to = self.landing(&soft.lean, (-soft.dx, -soft.dy), place);
        let mut hole = layer.cover().blurred(soft.blur * self.zoom.size());
        hole.left = hole.left.saturating_add(pixels(to.0[4]));
        hole.top = hole.top.saturating_add(pixels(to.0[5]));
        hole
    }

    /// The mirror image below something.
    fn mirror(&mut self, layer: &crate::canvas::Layer, effects: &Effects, place: &Place) {
        let Some(mirror) = &effects.mirror else {
            return;
        };
        let place = place.or_that_of(layer);
        let image = self.mirrored(layer, mirror, &place);
        if let Some(image) = image.filter(|_| !self.canvas.late()) {
            self.canvas
                .lay(&image.blurred(mirror.blur * self.zoom.size()));
        }
    }

    /// The mirror image of something.
    fn mirrored(
        &self,
        layer: &crate::canvas::Layer,
        mirror: &Mirror,
        place: &Place,
    ) -> Option<crate::canvas::Layer> {
        let ((from, to), (start, end)) = (mirror.strong, mirror.reach);
        let left = |at: f64| {
            if at > end.max(start) {
                return 0.0;
            }
            let done = ((at - start) / (end - start).max(1e-6)).clamp(0.0, 1.0);
            from + (to - from) * done
        };
        let [_, b, c, _, ..] = place.m.0;
        let level = b.abs() < 1e-9 && c.abs() < 1e-9;
        let lean = mirror.lean;
        let sheet = (self.canvas.width, self.canvas.height);
        // Letters are mirrored at the line they stand on.
        let place = match place.foot {
            Some(foot) => Place {
                frame: [
                    place.frame[0],
                    place.frame[1],
                    place.frame[2],
                    foot - place.frame[1],
                ],
                foot: None,
                ..*place
            },
            None => *place,
        };
        let [l, t, r, b] = place.bounds();
        let usual = lean.scale == (1.0, -1.0) && lean.skew == (0.0, 0.0) && lean.at.1 == 1.0;
        if usual && (level || !lean.turns) && mirror.fades == 90.0 && mirror.gap.0.abs() < 1e-6 {
            let high = (b - t).max(1.0);
            let gap = mirror.gap.1 * self.zoom.0[3];
            return layer.mirrored(b, gap, sheet.1, |below| left(below / high));
        }
        let back = if lean.turns {
            place.m.inverse()?
        } else {
            Matrix::ONE
        };
        let (x, y, w, h) = if lean.turns {
            let [x, y, w, h] = place.frame;
            (x, y, w, h)
        } else {
            (l, t, r - l, b - t)
        };
        let (s, c) = mirror.fades.to_radians().sin_cos();
        let along = |x: f64, y: f64| x * c + y * s;
        let ends = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(x, y)| along(x, y));
        let near = ends.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let far = ends.into_iter().fold(f64::INFINITY, f64::min);
        let long = (near - far).max(1e-6);
        layer
            .clone()
            .faded(|x, y| {
                let (x, y) = back.apply(x, y);
                let at = (near - along(x, y)) / long;
                if at < 0.0 { 0.0 } else { left(at) }
            })
            .put(
                &self.landing(&lean, mirror.gap, &place),
                sheet,
                mirror.blur * self.zoom.size() * 2.0,
            )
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
        let place = Place {
            m: *m,
            frame: [0.0, 0.0, frame.w, frame.h],
            foot: None,
        };
        for soft in &effects.soft {
            if soft.color[3] == 0 {
                continue;
            }
            let at = self
                .landing(&soft.lean, (soft.dx, soft.dy), &place)
                .then_inner(*m);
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
                    let at = self
                        .landing(&soft.lean, (-soft.dx, -soft.dy), &place)
                        .then_inner(*m);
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
                // As large as on a slide shown dot by dot.
                cell: self.zoom.size().round().clamp(1.0, 1000.0) as i64,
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
                    .and_then(|n| self.deck.recolored(&n, shown, changes));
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
        let warp = props
            .iter()
            .find_map(|p| p.child(ns::A, "prstTxWarp"))
            .filter(|w| w.attr("prst").is_some_and(|n| n != "textNoShape"));
        let mut paras = self.paragraphs(body, &styles);
        if paras
            .iter()
            .all(|p| p.bullet.is_none() && p.spans.iter().all(|s| s.text.trim().is_empty()))
        {
            return;
        }
        let (mut x, mut y, mut w, mut h) = frame;
        let (mut l, mut t, mut r, mut b) = (
            inset("lIns", 7.2),
            inset("tIns", 3.6),
            inset("rIns", 7.2),
            inset("bIns", 3.6),
        );
        let mut m = *m;
        // Text that runs downwards or upwards: the frame lies on its side.
        let run = Run::of(attr("vert"));
        run.stand(&mut paras);
        if run.turn != 0.0 {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            m = m.then_inner(Matrix::turn(run.turn, cx, cy));
            (x, y, w, h) = (cx - h / 2.0, cy - w / 2.0, h, w);
            // The sides are those of the shape.
            (l, t, r, b) = if run.turn > 0.0 {
                (t, r, b, l)
            } else {
                (b, l, t, r)
            };
        }
        if let Some(turn) = props.iter().find_map(|p| number(p, "rot")) {
            m = m.then_inner(Matrix::turn(turn / 60_000.0, x + w / 2.0, y + h / 2.0));
        }
        let frame = (x + l, y + t, (w - l - r).max(1.0), (h - t - b).max(0.0));
        let columns = attr("numCol")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 16);
        let gap = inset("spcCol", 0.0);
        let wraps = attr("wrap") != Some("none");
        let width = (frame.2 - gap * (columns - 1) as f64) / columns as f64;
        let bent = warp.and_then(|w| w.attr("prst"));
        let wraps = wraps && !bent.is_some_and(crate::warp::runs_along);
        let mut laid = text::lay(&paras, wraps.then_some(width), styles.scale, styles.less);
        laid.back = run.back;
        self.tell_cut(&laid);
        let anchor = match attr("anchor") {
            Some("ctr") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        };
        let middle = attr("anchorCtr").is_some_and(|v| v == "1" || v == "true");
        let mut board = self.board(&paras, bent.is_some());
        let whole = laid.draw(
            &mut board,
            &m,
            &paras,
            (frame.0, frame.1, width, frame.3),
            anchor,
            (columns, gap),
            middle,
        );
        let kept = board.kept;
        self.tell_missing(whole);
        if let Some(mut kept) = kept {
            if let (Some(name), Some(warp)) = (bent, warp) {
                let guides = guides(warp);
                let room = [x, y, w, h];
                if !crate::warp::bend(&mut kept, name, &guides, room) {
                    self.look.note("text of an unknown form is drawn straight");
                }
            }
            self.marks(&kept, &m, styles.part);
        }
    }

    /// What text is drawn on: the picture, or a list if some of it needs
    /// more than one colour.
    fn board(&mut self, paras: &[Para], bent: bool) -> Board<'_> {
        let fancy = |s: &Span| s.fancy.is_some();
        let keeps = bent
            || paras
                .iter()
                .any(|p| p.spans.iter().any(fancy) || p.bullet.as_ref().is_some_and(fancy));
        Board {
            canvas: &mut self.canvas,
            kept: keeps.then(Kept::default),
            gaps: self.deck.gaps.as_ref(),
        }
    }

    /// Draws one line of text from a point on its baseline.
    pub fn line_of_text(&mut self, m: &Matrix, look: &Span, text: &str, at: (f64, f64)) {
        let mut board = self.board(&[], look.fancy.is_some());
        if let Some(kept) = &mut board.kept {
            kept.rows.push(RowAt {
                frame: [
                    at.0,
                    at.1 - look.size * look.face.ascent,
                    text::width(look, text),
                    look.size * look.face.line,
                ],
                base: at.1,
                align: Align::Left,
                drop: 0.0,
            });
        }
        let whole = board.span(m, look, text, at, 0.0);
        let kept = board.kept;
        self.tell_missing(whole);
        if let Some(kept) = kept {
            self.marks(&kept, m, "");
        }
    }

    /// Draws letters that were kept.
    pub fn marks(&mut self, kept: &Kept, m: &Matrix, part: &str) {
        if kept.cut {
            self.look.note("the end of a very long text is missing");
        }
        let source = Source {
            part,
            group_fill: None,
            drawing: false,
        };
        for run in kept.marks.chunk_by(|a, b| a.run == b.run) {
            if self.canvas.late() {
                return;
            }
            let row = kept.rows.get(run[0].row).copied().unwrap_or(RowAt {
                frame: [0.0; 4],
                base: 0.0,
                align: text::Align::Left,
                drop: 0.0,
            });
            let effects = run
                .iter()
                .find_map(|k| k.fancy.as_ref())
                .map(|f| &f.effects)
                .filter(|e| **e != Effects::default());
            let Some(effects) = effects else {
                for mark in run {
                    self.mark(mark, m, &row, source);
                }
                continue;
            };
            // What lies under the letters casts no shadow.
            let (below, run): (Vec<_>, Vec<_>) = run.iter().partition(|k| k.fancy.is_none());
            for mark in below {
                self.mark(mark, m, &row, source);
            }
            let bounds = |k: &&text::Mark| {
                let pen = k.pen.as_ref().map_or(0.0, |p| p.width);
                let b = k.outline.bounds()?;
                Some([b[0] - pen, b[1] - pen, b[2] + pen, b[3] + pen])
            };
            let Some(b) = run.iter().filter_map(bounds).reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            }) else {
                continue;
            };
            let [_, y, _, h] = row.frame;
            let effects = effects.on_letters(h / 1.2);
            let Some(layer) = self.apart(m, b, &effects, |page, m| {
                for mark in &run {
                    page.mark(mark, m, &row, source);
                }
            }) else {
                continue;
            };
            let place = Place {
                m: *m,
                frame: [b[0], y, b[2] - b[0], h],
                foot: Some(row.base),
            };
            self.cast(layer, &effects, &place);
        }
    }

    /// Something drawn by itself on a sheet of its own size. `b` is where it
    /// lies: left, top, right, bottom. What lies outside of the slide is drawn
    /// as far as the effects can bring something of it onto the slide.
    fn apart(
        &mut self,
        m: &Matrix,
        b: [f64; 4],
        effects: &Effects,
        draw: impl Fn(&mut Self, &Matrix),
    ) -> Option<crate::canvas::Layer> {
        let place = Place {
            m: *m,
            frame: [b[0], b[1], b[2] - b[0], b[3] - b[1]],
            foot: None,
        };
        let (w, h) = (self.canvas.width as f64, self.canvas.height as f64);
        let size = self.zoom.size();
        let near = effects
            .soft
            .iter()
            .chain(&effects.inner)
            .map(|s| s.blur + s.grow * 2.0 + s.dx.abs() + s.dy.abs())
            .fold(effects.edge.max(effects.blur), f64::max);
        let near = (near * size * 2.0 + 8.0).min(w.max(h));
        // What is pressed or mirrored may come from further away.
        let far = effects.mirror.is_some() || effects.soft.iter().any(|s| !s.lean.is_plain());
        let bounds = place.bounds();
        let within = |x: f64, y: f64| {
            let [l, t, r, b] = bounds;
            let (l, t) = (l.floor().max(-x) - 1.0, t.floor().max(-y) - 1.0);
            let (r, b) = (r.ceil().min(w + x) + 1.0, b.ceil().min(h + y) + 1.0);
            [l, t, r, b]
        };
        let mut area = within(near, near);
        if far {
            let all = within(w, h);
            let dots = (all[2] - all[0]) * (all[3] - all[1]);
            if dots <= (w * h * 2.0).max(4.0e6) {
                area = all;
            }
        }
        let [l, t, r, b] = area;
        if !(r > l && b > t) {
            return None;
        }
        let (wide, high) = ((r - l) as usize, (b - t) as usize);
        let mut sheet = Canvas::new(wide, high);
        sheet.deadline = self.canvas.deadline;
        let whole = std::mem::replace(&mut self.canvas, sheet);
        let moved = Matrix::shift(-l, -t).then_inner(*m);
        let [black, white] = [0u8, 255].map(|ground| {
            self.canvas.data = vec![ground; wide * high * 4];
            draw(self, &moved);
            std::mem::take(&mut self.canvas.data)
        });
        self.canvas = whole;
        let layer = crate::canvas::Layer::between(&black, &white, wide)?;
        Some(layer.moved(l as i64, t as i64))
    }

    fn mark(&mut self, mark: &text::Mark, m: &Matrix, row: &RowAt, source: Source) {
        let cover = match &mark.pen {
            Some(pen) => self.canvas.cover(&mark.outline, m, Some(pen)),
            None => self
                .canvas
                .cover_by(&mark.outline, m, None, zeno::Fill::NonZero),
        };
        let Some(cover) = cover else { return };
        let fancy = mark.fancy.as_ref();
        let fill = match &mark.ink {
            Ink::Color(c) => return self.canvas.paint(&cover, &Paint::Solid(*c), m),
            Ink::Picture(pixels, frame) => {
                let paint = Paint::Picture {
                    pixels,
                    frame: *frame,
                    opacity: 1.0,
                    tiles: None,
                };
                return self.canvas.paint(&cover, &paint, m);
            }
            Ink::Fill => fancy.and_then(|f| f.fill.as_ref()),
            Ink::Edge => fancy.and_then(|f| f.edge.as_ref()).map(|l| &l.fill),
        };
        // A fill goes over the whole line of text.
        let [x, y, w, h] = row.frame;
        let frame = Frame {
            w,
            h,
            ..Frame::default()
        };
        if let Some(fill) = fill {
            let m = m.then_inner(Matrix::shift(x, y));
            self.cover(&cover, &m, fill, frame, source);
        }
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
            if let Some(b) = &mut bullet
                && let Some(kind) = mark_of_list(&all)
                && let Some(blip) = kind.child(ns::A, "blip")
            {
                b.picture = self.dot(blip, styles.part);
                if b.picture.is_none() {
                    self.look
                        .note("a picture that marks a list is shown as a dot");
                }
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
                    // Left is left, also for what is read from the right.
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
                upright: Upright::None,
                spans,
            });
        }
        out
    }

    /// The picture that marks a list. The paragraph may name it, or the
    /// layout or the master behind it.
    fn dot(&self, blip: &Element, part: &str) -> Option<Rc<Pixels>> {
        let key = std::ptr::from_ref(blip) as usize;
        if let Some(known) = self.dots.borrow().get(&key) {
            return known.clone();
        }
        let holds = |root: &Element| {
            let mut found = false;
            root.walk(&mut |e| found |= std::ptr::eq(e, blip));
            found
        };
        let behind = [&self.layout, &self.master];
        let above = behind
            .into_iter()
            .zip(&self.above)
            .find(|(root, _)| root.as_ref().is_some_and(|r| holds(r)))
            .map(|(_, name)| name.as_str())
            .or_else(|| holds(&self.deck.root).then_some(self.deck.main.as_str()));
        let shown = (self.canvas.width * self.canvas.height) as u64;
        let picture = blip
            .attr_ns(ns::R, "embed")
            .and_then(|id| self.deck.package.target(above.unwrap_or(part), id))
            .and_then(|n| self.deck.picture(&n, shown).ok());
        if above.is_some() {
            self.dots.borrow_mut().insert(key, picture.clone());
        }
        picture
    }

    /// The style of a run; its text is filled in by the caller.
    fn span(&self, text: &str, own: Option<&Element>, chars: &Chars) -> Span {
        let styles = chars.styles;
        let near = || own.into_iter().chain(chars.near.iter().copied());
        let all = || near().chain(chars.far.iter().copied());
        let flag = |n: &str| all().find_map(|e| yes(e, n));
        let solid = |e: &Element| -> Option<(Rgba, Option<Fill>)> {
            let fill = self.look.fill(fill_of(e)?, None);
            let c = match &fill {
                Fill::Solid(c) => return Some((*c, None)),
                Fill::None => return Some(([0; 4], None)),
                Fill::Linear { stops, .. } | Fill::Path { stops, .. } => {
                    stops.first().map_or([0, 0, 0, 255], |s| s.1)
                }
                Fill::Pattern { fore, .. } => *fore,
                Fill::Picture { .. } => [128, 128, 128, 255],
                Fill::Group => return None,
            };
            Some((c, Some(fill)))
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
        let (color, fill) = linked
            .map(|c| (c, None))
            .or_else(|| near().find_map(solid))
            .or(styles.color.map(|c| (c, None)))
            .or_else(|| chars.far.iter().find_map(|e| solid(e)))
            .or_else(|| {
                let [r, g, b] = self.look.slot("tx1")?;
                Some(([r, g, b, 255], None))
            })
            .unwrap_or(([0, 0, 0, 255], None));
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
            .and_then(|l| self.look.line(&[l], None));
        let (edge, rich) = match edge {
            Some(l) => match &l.fill {
                Fill::Solid(c) => (Some((l.pen.width, *c)), None),
                _ => (None, Some(l)),
            },
            None => (None, None),
        };
        let effects = near()
            .find_map(effects_in)
            .map(|e| self.look.effects(Some(e), None))
            .unwrap_or_default();
        let fancy = Fancy {
            fill,
            edge: rich,
            effects,
        };
        let fancy = (fancy != Fancy::default()).then(|| Rc::new(fancy));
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
        // What the style of a table says goes before the usual styles.
        let kept = |n: &str, style: Option<bool>| {
            let close = near().find_map(|e| yes(e, n));
            close.or(style).or_else(|| flag(n)).unwrap_or(false)
        };
        let bold = kept("b", styles.bold);
        let heavy = face.to_ascii_lowercase();
        Span {
            text: text.to_owned(),
            size,
            bold: bold || heavy.contains("semibold") || heavy.contains("black"),
            italic: kept("i", styles.italic),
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
            tracking: all()
                .find_map(|e| number(e, "spc"))
                .unwrap_or(0.0)
                .clamp(-400_000.0, 400_000.0)
                / 100.0,
            face: Face::of(&face),
            edge,
            fancy,
            upright: Upright::None,
            formula: None,
            picture: None,
            gap: own.and_then(|o| o.attr(GAP)?.parse().ok()),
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
        let kind = mark_of_list(all)?;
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
        // It has the fill of the text unless it has a colour of its own.
        let own = props().any(|e| e.local() == "buClr");
        let fancy = first.fancy.as_ref().map(|f| {
            Rc::new(Fancy {
                fill: f.fill.clone().filter(|_| !own),
                edge: f.edge.clone().filter(|_| numbered),
                effects: f.effects.clone(),
            })
        });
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
            fancy,
            upright: Upright::None,
            formula: None,
            picture: None,
            gap: None,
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
            let style = self.table_style(table).0;
            let ground = style.as_ref().and_then(|s| s.child(ns::A, "tblBg"));
            let of_style = ground
                .and_then(|b| b.child(ns::A, "effectRef"))
                .and_then(|r| Some((number(r, "idx")? as u32, self.look.color_in(r, None))));
            let list = list.or_else(|| ground?.path(ns::A, &["effect", "effectLst"]));
            let effects = self.look.effects(list, of_style);
            if self.layers(&effects, false, "a table") {
                // The words of a table have no shadow and no reflection.
                self.wordless = true;
                self.layer(
                    &effects,
                    &m,
                    (&frame, 0.0),
                    &Stand::default(),
                    None,
                    &|page| {
                        page.graphic(el, source, space);
                    },
                );
                self.wordless = false;
                self.alone = true;
                self.graphic(el, source, space);
                self.alone = false;
                return;
            }
            self.table(table, &m, frame.w, source);
            return;
        }
        if let Some(chart) = data.child(ns::C, "chart") {
            let name = chart
                .attr_ns(ns::R, "id")
                .and_then(|id| self.deck.package.target(source.part, id));
            let name = name.unwrap_or_default();
            let part = self.deck.part(&name).ok();
            self.deck.forget(&name);
            if let Some(part) = part {
                let around = std::mem::replace(&mut self.chart, name);
                crate::chart::draw(self, &part, &m, frame.w, frame.h);
                self.chart = around;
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

    /// The style of a table, and whether it has plain lines for want of one.
    fn table_style(&self, table: &Element) -> (Option<Element>, bool) {
        let id = table
            .child(ns::A, "tblPr")
            .and_then(|p| p.child(ns::A, "tableStyleId"))
            .map(|e| e.text().trim().to_owned());
        // Without a style, lines that are not said anything about are there.
        let Some(id) = id else { return (None, true) };
        let listed = self
            .deck
            .table_styles
            .iter()
            .flat_map(Element::elements)
            .find(|s| s.attr("styleId") == Some(&id));
        if let Some(s) = listed {
            return (Some(s.clone()), false);
        }
        match id.to_ascii_uppercase().as_str() {
            "{5940675A-B579-460E-94D1-54222C63F5DA}" => (None, true),
            "{2D5ABB26-0587-4C30-8999-92F81FD0307C}" => (None, false),
            _ => {
                let known = crate::tables::known(&id);
                if known.is_none() {
                    self.look
                        .note("a table style that is not in the file is left out");
                }
                (known, false)
            }
        }
    }

    fn table(&mut self, table: &Element, m: &Matrix, wide: f64, source: Source) {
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
        let (style, gridded) = self.table_style(table);
        let grid = if gridded {
            GRID.get_or_init(grid_line)
        } else {
            &None
        };
        let (count_r, count_c) = (rows.len(), widths.len());
        // The pieces of the style for a cell, the strongest first.
        let pieces = |r: usize, c: usize| -> Vec<&Element> {
            let Some(s) = &style else { return Vec::new() };
            let (first_r, last_r) = (on("firstRow"), on("lastRow"));
            let (first_c, last_c) = (on("firstCol"), on("lastCol"));
            let mut names = Vec::new();
            let (at_top, at_end) = (first_r && r == 0, last_r && r + 1 == count_r);
            let (at_left, at_right) = (first_c && c == 0, last_c && c + 1 == count_c);
            for (name, there) in [
                ("nwCell", at_top && at_left),
                ("neCell", at_top && at_right),
                ("swCell", at_end && at_left),
                ("seCell", at_end && at_right),
            ] {
                if there {
                    names.push(name);
                }
            }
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
                // Text that runs downwards does not make its row higher.
                let aside = Run::of(props.and_then(|p| p.attr("vert"))).turn != 0.0;
                let tall = if aside {
                    0.0
                } else {
                    text::lay(&paras, Some((w - insets[0] - insets[2]).max(1.0)), 1.0, 0.0).height
                };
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
        // One that is read from the right begins at the right side of its
        // frame.
        let rtl = on("rtl");
        let moved;
        let m = if rtl {
            moved = m.then_inner(Matrix::shift(wide - xs[count_c], 0.0));
            &moved
        } else {
            m
        };
        let place = |c: &Cell| {
            let (x, y) = (xs[c.c], ys[c.r]);
            let (w, h) = (xs[c.c + c.cols] - x, ys[c.r + c.rows] - y);
            // Read from the right the first column is the last one.
            (if rtl { xs[count_c] - x - w } else { x }, y, w, h)
        };
        if let Some(ground) = style.as_ref().and_then(|s| s.child(ns::A, "tblBg")) {
            let fill = ground
                .child(ns::A, "fill")
                .and_then(fill_of)
                .map(|f| self.look.fill(f, None))
                .or_else(|| {
                    let r = ground.child(ns::A, "fillRef")?;
                    let i = number(r, "idx")? as u32;
                    Some(self.look.style_fill(i, self.look.color_in(r, None)))
                });
            let (w, h) = (xs[count_c], ys[count_r]);
            let frame = Frame {
                w,
                h,
                ..Frame::default()
            };
            if let Some(fill) = fill {
                self.fill(&Outline::rect(0.0, 0.0, w, h), m, &fill, frame, source);
            }
        }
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
        // A line between two cells is that of the stronger part of the style,
        // also where that part says that there is none.
        let mut strongest: HashMap<(usize, usize, bool), usize> = HashMap::new();
        let mut lines = Vec::new();
        for cell in &cells {
            if self.canvas.late() {
                return;
            }
            let (x, y, w, h) = place(cell);
            let (end_r, end_c) = (cell.r + cell.rows, cell.c + cell.cols);
            let parts = pieces(cell.r, cell.c);
            // Left is where the first column is.
            let (near, far) = if rtl { (x + w, x) } else { (x, x + w) };
            let sides = [
                (
                    "lnL",
                    "left",
                    "insideV",
                    cell.c == 0,
                    [(near, y), (near, y + h)],
                ),
                (
                    "lnR",
                    "right",
                    "insideV",
                    end_c == count_c,
                    [(far, y), (far, y + h)],
                ),
                ("lnT", "top", "insideH", cell.r == 0, [(x, y), (x + w, y)]),
                (
                    "lnB",
                    "bottom",
                    "insideH",
                    end_r == count_r,
                    [(x, y + h), (x + w, y + h)],
                ),
                ("lnTlToBr", "", "", true, [(x, y), (x + w, y + h)]),
                ("lnBlToTr", "", "", true, [(x, y + h), (x + w, y)]),
            ];
            for (own, outer, inner, edge, ends) in sides {
                if own == "lnT" && said.contains(&(cell.r, cell.c, true))
                    || own == "lnL" && said.contains(&(cell.r, cell.c, false))
                {
                    continue;
                }
                let found = match cell.props.and_then(|p| p.child(ns::A, own)) {
                    Some(l) => Some((20, self.look.line(&[l], None))),
                    None if outer.is_empty() => None,
                    None if grid.is_some() => {
                        let line = grid.as_ref().and_then(|l| self.look.line(&[l], None));
                        Some((19, line))
                    }
                    None => parts.iter().find_map(|p| {
                        // Rows end only above and below before the edge of
                        // the table, columns only at their sides.
                        let within = match p.local() {
                            "wholeTbl" => true,
                            "firstRow" | "lastRow" | "band1H" | "band2H" => inner == "insideV",
                            "firstCol" | "lastCol" | "band1V" | "band2V" => inner == "insideH",
                            _ => false,
                        };
                        let name = if edge || !within { outer } else { inner };
                        let side = p.path(ns::A, &["tcStyle", "tcBdr", name])?;
                        let line = if let Some(l) = side.child(ns::A, "ln") {
                            self.look.line(&[l], None)
                        } else {
                            let r = side.child(ns::A, "lnRef")?;
                            let i = number(r, "idx")? as u32;
                            self.look.line(&[], Some((i, self.look.color_in(r, None))))
                        };
                        Some((rank(p.local()), line))
                    }),
                };
                let Some((strength, line)) = found else {
                    continue;
                };
                let first = match own {
                    "lnL" => (cell.r, cell.c, false),
                    "lnR" => (cell.r, end_c, false),
                    "lnT" => (cell.r, cell.c, true),
                    "lnB" => (end_r, cell.c, true),
                    _ => (usize::MAX, usize::MAX, false),
                };
                if first.0 != usize::MAX {
                    let most = strongest.entry(first).or_insert(strength);
                    *most = strength.max(*most);
                }
                lines.push((first, strength, line, ends));
            }
        }
        lines.retain(|(at, strength, ..)| strongest.get(at).is_none_or(|most| strength >= most));
        lines.sort_by_key(|l| l.1);
        for (_, _, line, [a, b]) in lines {
            let Some(line) = line else { continue };
            let o = Outline(vec![Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
            if let Some(c) = self.canvas.cover(&o, m, Some(&line.pen)) {
                self.cover(&c, m, &line.fill, Frame::default(), source);
            }
        }
        for cell in &cells {
            if cell.body.is_none() {
                continue;
            }
            let (x, y, w, h) = place(cell);
            let [l, t, r, b] = cell.insets;
            // Text that runs downwards: the room in the cell lies on its
            // side.
            let run = Run::of(cell.props.and_then(|p| p.attr("vert")));
            let (mut x, mut y, mut w, mut h) = (x + l, y + t, w - l - r, h - t - b);
            let mut m = *m;
            if run.turn != 0.0 {
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                m = m.then_inner(Matrix::turn(run.turn, cx, cy));
                (x, y, w, h) = (cx - h / 2.0, cy - w / 2.0, h, w);
            }
            let width = w.max(1.0);
            if self.canvas.late() || self.wordless {
                return;
            }
            let turned;
            let paras = if run.upright == Upright::None {
                &cell.paras
            } else {
                let mut own = cell.paras.clone();
                run.stand(&mut own);
                turned = own;
                &turned
            };
            let mut laid = text::lay(paras, Some(width), 1.0, 0.0);
            laid.back = run.back;
            self.tell_cut(&laid);
            let anchor = match cell.props.and_then(|p| p.attr("anchor")) {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            };
            let mut board = self.board(paras, false);
            let whole = laid.draw(
                &mut board,
                &m,
                paras,
                (x, y, width, h),
                anchor,
                (1, 0.0),
                false,
            );
            let kept = board.kept;
            self.tell_missing(whole);
            if let Some(kept) = kept {
                self.marks(&kept, &m, source.part);
            }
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
    pub fn chart_fill(&mut self, o: &Outline, m: &Matrix, fill: &Fill, w: f64, h: f64) {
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
        let part = self.chart.clone();
        let source = Source {
            part: &part,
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
        let part = self.chart.clone();
        let source = Source {
            part: &part,
            group_fill: None,
            drawing: false,
        };
        if let Some(c) = self.canvas.cover(o, m, Some(&line.pen)) {
            self.cover(&c, m, &line.fill, Frame::default(), source);
        }
    }
}

/// The values of the guides a preset is changed by.
fn guides(el: &Element) -> Vec<(String, f64)> {
    let list = el.child(ns::A, "avLst");
    list.into_iter()
        .flat_map(Element::elements)
        .take(16)
        .filter_map(|g| {
            let v = g.attr("fmla")?.strip_prefix("val ")?.trim().parse::<f64>();
            let v = v.ok().filter(|v| v.is_finite())?;
            Some((g.attr("name")?.to_owned(), v))
        })
        .collect()
}

/// What stands before the paragraphs of a list: the first that is said
/// about it.
fn mark_of_list<'e>(all: &[&'e Element]) -> Option<&'e Element> {
    all.iter()
        .flat_map(|l| l.elements())
        .find(|e| matches!(e.local(), "buNone" | "buChar" | "buAutoNum" | "buBlip"))
}

/// Which way the lines of a text run.
struct Run {
    /// How far the text as a whole is turned, in degrees.
    turn: f64,
    upright: Upright,
    /// Whether its lines follow each other from left to right, although they
    /// run downwards.
    back: bool,
}

impl Run {
    fn of(vert: Option<&str>) -> Self {
        let (turn, upright, back) = match vert {
            Some("vert") => (90.0, Upright::None, false),
            Some("vert270") => (-90.0, Upright::None, false),
            Some("eaVert") => (90.0, Upright::Wide, false),
            Some("mongolianVert") => (90.0, Upright::Wide, true),
            Some("wordArtVert") => (90.0, Upright::All, true),
            Some("wordArtVertRtl") => (90.0, Upright::All, false),
            _ => (0.0, Upright::None, false),
        };
        Self {
            turn,
            upright,
            back,
        }
    }

    fn stand(&self, paras: &mut [Para]) {
        if self.upright == Upright::None {
            return;
        }
        for p in paras {
            p.upright = self.upright;
            for s in p.spans.iter_mut().chain(&mut p.bullet) {
                s.upright = self.upright;
            }
        }
    }
}

/// Where something lies that casts a shadow.
#[derive(Clone, Copy)]
struct Place {
    /// From its own points to the pixels.
    m: Matrix,
    /// Its box: x, y, width and height.
    frame: [f64; 4],
    /// Where letters stand, which are mirrored there.
    foot: Option<f64>,
}

impl Place {
    /// What has no frame of its own, such as the bars of a chart, has that
    /// of its picture.
    fn or_that_of(&self, layer: &crate::canvas::Layer) -> Self {
        if self.frame[2] > 0.0 || self.frame[3] > 0.0 {
            return *self;
        }
        let c = layer.cover();
        Self {
            m: Matrix::ONE,
            frame: [c.left as f64, c.top as f64, c.width as f64, c.height as f64],
            foot: None,
        }
    }

    /// The box around it in the picture: left, top, right, bottom.
    fn bounds(&self) -> [f64; 4] {
        let [x, y, w, h] = self.frame;
        let ends = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        let ends = ends.map(|(x, y)| self.m.apply(x, y));
        let low = |f: fn(&(f64, f64)) -> f64| ends.iter().map(f).fold(f64::INFINITY, f64::min);
        let high = |f: fn(&(f64, f64)) -> f64| ends.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
        [low(|p| p.0), low(|p| p.1), high(|p| p.0), high(|p| p.1)]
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
    pub fn begin_marks(&mut self, props: Option<&Element>, style: Option<u32>) {
        let own = props.is_some_and(|p| p.child(ns::A, "effectLst").is_some());
        let styled = style
            .filter(|_| !own)
            .and_then(|i| self.look.effect_style(i)?.child(ns::A, "effectLst"))
            .is_some_and(|l| l.elements().next().is_some());
        self.marks = (styled
            || props.is_some_and(|p| {
                ["effectLst", "sp3d"].iter().any(|n| {
                    p.child(ns::A, n)
                        .is_some_and(|e| e.elements().next().is_some())
                })
            }))
        .then(Vec::new);
    }

    /// Draws what was kept, with these effects.
    pub fn end_marks(&mut self, props: Option<&Element>, style: Option<u32>, m: &Matrix) {
        let Some(marks) = self.marks.take() else {
            return;
        };
        let effects = self.look.effects(
            props.and_then(|p| p.child(ns::A, "effectLst")),
            style.map(|i| (i, None)),
        );
        // Nothing in a chart is turned.
        let body = Solid::of(None, props.and_then(|p| p.child(ns::A, "sp3d")), &self.look);
        let stand = Stand {
            body,
            ..Stand::default()
        };
        let draw = |page: &mut Self, marks: &[Drawn]| {
            for mark in marks {
                match &mark.paint {
                    MarkPaint::Fill(fill, w, h) => {
                        page.chart_fill(&mark.outline, &mark.m, fill, *w, *h);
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
            self.layer(
                &effects,
                m,
                (&frame, 0.0),
                &stand,
                None,
                &|page: &mut Self| {
                    if page.only != Some(Only::Words) {
                        draw(page, body);
                    }
                },
            );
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

/// How strong a part of a table style is beside the others.
fn rank(part: &str) -> usize {
    match part {
        "wholeTbl" => 1,
        "band1V" | "band2V" => 2,
        "band1H" | "band2H" => 3,
        "lastCol" => 4,
        "firstCol" => 5,
        "lastRow" => 6,
        "firstRow" => 7,
        _ => 8,
    }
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
