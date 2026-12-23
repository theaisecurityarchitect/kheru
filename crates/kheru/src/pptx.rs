//! Writes a scene as a PPTX file.

use kheru_ooxml::chartex;
use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::docprops::{CoreProps, app_xml};
use kheru_ooxml::drawing::{Effects, Fill, Geometry, Line, PictureFill, ShapeProps, Transform};
use kheru_ooxml::image::Format;
use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::table as dml_table;
use kheru_ooxml::text as dml;
use kheru_ooxml::units::{Emu, angle};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use kheru_ooxml::xml::{Attr, Element, Node, XmlWriter};
use kheru_ooxml::{Error, ns};

use crate::design::{Design, LayoutDef, PhDef};
use crate::media::{Play, Source};
use crate::model::{Info, Mask, VAlign};
use crate::scene::{
    Comment, Media, Ph, PhKind, PictureShape, Rect, Remark, SceneSlide, Shape, ShapeKind,
    TableShape, TextShape,
};
use crate::text::{LinkTarget, Text, level_props, to_body};

const CT_PRESENTATION: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
const CT_LAYOUT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml";
const CT_MASTER: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml";
const CT_NOTES_MASTER: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml";
const CT_NOTES: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";
pub(crate) const CT_COMMENTS: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.comments+xml";
const CT_COMMENT_AUTHORS: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml";
/// The comments PowerPoint has written since 2021, which are built in
/// another way.
/// The content type of the comments PowerPoint writes since 2021.
pub(crate) const CT_MODERN_COMMENTS: &str = "application/vnd.ms-powerpoint.comments+xml";
pub(crate) const REL_MODERN_COMMENTS: &str =
    "http://schemas.microsoft.com/office/2018/10/relationships/comments";
const CT_PEOPLE: &str = "application/vnd.ms-powerpoint.authors+xml";
const REL_PEOPLE: &str = "http://schemas.microsoft.com/office/2018/10/relationships/authors";
const NS_P188: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
/// The most people a file may name as authors of comments.
const MAX_AUTHORS: usize = 10_000;
const CT_PRES_PROPS: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml";
const CT_VIEW_PROPS: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml";
const CT_TABLE_STYLES: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml";

const NS_P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const NS_DECORATIVE: &str = "http://schemas.microsoft.com/office/drawing/2017/decorative";

/// Everything a file is written from.
pub struct Scene<'a> {
    /// Whether comments are written in the form PowerPoint writes since 2021.
    pub newer_comments: bool,
    /// The design.
    pub design: &'a Design,
    /// The slides.
    pub slides: &'a [SceneSlide],
    /// The pictures the slides use.
    pub media: &'a [Media],
    /// The sounds and films.
    pub clips: &'a [crate::media::Clip],
    /// Information about the presentation.
    pub info: &'a Info,
    /// The language.
    pub lang: Option<&'a str>,
    /// The file the design was read from, if any: the slides are written
    /// into it.
    pub template: Option<&'a crate::template::Template>,
    /// With a file that is changed: which of its slides stay, and where
    /// the new ones go. Without it all slides of a template are replaced.
    pub plan: Option<&'a Plan>,
    /// How large the parts of the file may get.
    pub limits: &'a kheru_ooxml::Limits,
    /// When the work has to be done, if there is a limit.
    pub deadline: Option<std::time::Instant>,
}

/// Where a slide of the finished file comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Slot {
    /// A slide of the file that is changed, by the name of its part.
    Kept(String),
    /// A new slide, by its place among the slides of the scene.
    New(usize),
}

/// How an existing file is changed, beyond what was already changed inside
/// its parts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// The slides of the finished file in their order.
    pub order: Vec<Slot>,
    /// New speaker notes for slides that stay, by the name of the slide's part.
    pub notes: Vec<(String, Text)>,
    /// Pictures that are already in the file: their number among the
    /// pictures of the scene, and the name of their part.
    pub media: Vec<(usize, String)>,
    /// Sounds that are already in the file, in the same way.
    pub clips: Vec<(usize, String)>,
    /// Comments to add to slides that stay, by the name of the slide's part.
    pub comments: Vec<(String, Vec<Comment>)>,
}

/// One person who wrote comments, as a file lists them.
#[derive(Debug, Clone, PartialEq)]
struct Author {
    id: u32,
    name: String,
    initials: String,
    /// The number of the last comment of this person.
    last: u32,
    /// Whether the file listed the person before.
    known: bool,
}

/// The people who wrote comments.
#[derive(Debug, Default)]
struct Authors {
    list: Vec<Author>,
    /// Numbers of people that comments of the file name but its list does
    /// not: they are not given to anybody else.
    orphans: std::collections::BTreeSet<u32>,
    /// Whether anything was signed since the list was read.
    used: bool,
}

impl Authors {
    /// The list a file holds. An entry without a number, or with one
    /// that is taken, is passed over.
    fn read(root: &Element, name: &str) -> Result<Self, Error> {
        if !root.is(ns::P, "cmAuthorLst") {
            return Err(Error::Package(format!(
                "{name} is not a list of the people who wrote comments"
            )));
        }
        let mut list: Vec<Author> = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        for e in root.elements().filter(|e| e.is(ns::P, "cmAuthor")) {
            let Some(id) = e.attr("id").and_then(|v| v.parse::<u32>().ok()) else {
                continue;
            };
            if !ids.insert(id) {
                continue;
            }
            if list.len() >= MAX_AUTHORS {
                return Err(Error::Package(format!(
                    "{name} names more than {MAX_AUTHORS} people"
                )));
            }
            list.push(Author {
                id,
                name: e.attr("name").unwrap_or_default().to_owned(),
                initials: e.attr("initials").unwrap_or_default().to_owned(),
                last: e.attr("lastIdx").and_then(|v| v.parse().ok()).unwrap_or(0),
                known: true,
            });
        }
        Ok(Self {
            list,
            orphans: std::collections::BTreeSet::new(),
            used: false,
        })
    }

    /// The place of a person in the list, who is added if new.
    fn find(&mut self, name: &str, initials: &str) -> Result<usize, Error> {
        if let Some(at) = self.list.iter().position(|a| a.name == name) {
            return Ok(at);
        }
        if self.list.len() >= MAX_AUTHORS {
            return Err(Error::Package(format!(
                "more than {MAX_AUTHORS} people wrote comments"
            )));
        }
        // The number after the highest one, or the first free one where
        // the highest cannot be counted on from.
        let taken = |id: u32| self.orphans.contains(&id) || self.list.iter().any(|a| a.id == id);
        let highest = self
            .list
            .iter()
            .map(|a| a.id)
            .chain(self.orphans.iter().copied())
            .max();
        let id = match highest {
            None => 0,
            Some(m) if m < i32::MAX as u32 => m + 1,
            Some(_) => (0..=MAX_AUTHORS as u32 * 2)
                .find(|id| !taken(*id))
                .ok_or_else(|| Error::Package("no number is left for an author".into()))?,
        };
        self.list.push(Author {
            id,
            name: name.to_owned(),
            initials: initials.to_owned(),
            last: 0,
            known: false,
        });
        Ok(self.list.len() - 1)
    }

    /// Signs one comment: the number of the person and of the comment.
    fn sign(&mut self, remark: &Remark) -> Result<(u32, u32), Error> {
        let at = self.find(&remark.author, &remark.initials)?;
        let author = &mut self.list[at];
        author.last = author
            .last
            .checked_add(1)
            .filter(|n| *n < i32::MAX as u32)
            .ok_or_else(|| {
                Error::Package(format!(
                    "the file leaves no number for another comment of {}",
                    author.name
                ))
            })?;
        self.used = true;
        Ok((author.id, author.last))
    }

    /// Takes note of a comment that is in the file already, so that no
    /// number is given twice.
    fn seen(&mut self, id: u32, idx: u32) {
        match self.list.iter_mut().find(|a| a.id == id) {
            Some(a) => a.last = a.last.max(idx),
            None => {
                if self.orphans.len() < MAX_AUTHORS {
                    self.orphans.insert(id);
                }
            }
        }
    }

    /// Takes note of all comments of a list of comments.
    fn seen_all(&mut self, root: &Element) {
        for e in root.elements().filter(|e| e.is(ns::P, "cm")) {
            let number = |key: &str| e.attr(key).and_then(|v| v.parse::<u32>().ok());
            if let (Some(id), Some(idx)) = (number("authorId"), number("idx")) {
                self.seen(id, idx);
            }
        }
    }
}

/// One person who wrote comments in the newer form.
#[derive(Debug)]
struct Person {
    id: String,
    name: String,
    initials: String,
    known: bool,
}

/// The people who wrote comments in the newer form.
#[derive(Debug, Default)]
struct People {
    list: Vec<Person>,
    /// Whether the list of the file was looked at.
    read: bool,
    /// How many comments and answers were written.
    count: u64,
    /// The numbers the comments of the file have.
    taken: BTreeSet<String>,
}

impl People {
    /// Writes who says something, when, and the number of it.
    fn sign(&mut self, w: &mut XmlWriter, remark: &Remark) -> Result<(), Error> {
        let at = match self.list.iter().position(|p| p.name == remark.author) {
            Some(at) => at,
            None => {
                if self.list.len() >= MAX_AUTHORS {
                    return Err(Error::Package(format!(
                        "more than {MAX_AUTHORS} people wrote comments"
                    )));
                }
                self.list.push(Person {
                    id: guid(&[&remark.author, "author"]),
                    name: remark.author.clone(),
                    initials: remark.initials.clone(),
                    known: false,
                });
                self.list.len() - 1
            }
        };
        let date = remark.date.as_deref().unwrap_or("2000-01-01T00:00:00Z");
        // The same remark may stand in the file already.
        let id = loop {
            self.count += 1;
            let count = self.count.to_string();
            let id = guid(&[&count, &remark.author, date, &remark.text, "comment"]);
            if self.taken.insert(id.clone()) {
                break id;
            }
        };
        w.attr("id", id);
        w.attr("authorId", &self.list[at].id);
        w.attr("created", format!("{}.000", date.trim_end_matches('Z')));
        Ok(())
    }
}

/// A number like those Windows gives to things, made from what the thing
/// is: the same input has to give the same file.
fn guid(parts: &[&str]) -> String {
    let hash = |mut h: u64| {
        for part in parts {
            for b in part.bytes().chain([0xFF]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3);
            }
            h ^= h >> 29;
        }
        h
    };
    let (a, b) = (hash(0xCBF2_9CE4_8422_2325), hash(0x8422_2325_CBF2_9CE4));
    format!(
        "{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}",
        a >> 32,
        (a >> 16) & 0xFFFF,
        a & 0xFFF,
        ((b >> 48) & 0x3FFF) | 0x8000,
        b & 0xFFFF_FFFF_FFFF
    )
}

/// Writes the text of a comment in the newer form, a paragraph a line.
fn newer_text(w: &mut XmlWriter, text: &str) {
    w.start("p188:txBody");
    w.start("a:bodyPr").end();
    w.start("a:lstStyle").end();
    for line in text.split('\n') {
        w.start("a:p");
        if !line.is_empty() {
            w.start("a:r").start("a:rPr").end();
            w.text_elem("a:t", line).end();
        }
        w.end();
    }
    w.end();
}

/// Writes one comment or one answer to a comment.
fn write_comment(
    w: &mut XmlWriter,
    remark: &Remark,
    (author, idx): (u32, u32),
    at: (f64, f64),
    parent: Option<(u32, u32)>,
    declare: bool,
) {
    w.start("p:cm");
    if declare {
        w.attr("xmlns:p", ns::P);
    }
    w.attr("authorId", author);
    // PowerPoint writes the moment without a zone.
    if let Some(date) = &remark.date {
        w.attr("dt", date.trim_end_matches('Z'));
    }
    w.attr("idx", idx);
    // The place counts in 576ths of an inch.
    let unit = |pt: f64| (pt * 8.0).round().clamp(0.0, 1_000_000.0) as i64;
    w.start("p:pos")
        .attr("x", unit(at.0))
        .attr("y", unit(at.1))
        .end();
    w.text_elem("p:text", &remark.text);
    w.start("p:extLst");
    w.start("p:ext")
        .attr("uri", "{C676402C-5697-4E1C-873F-D02D1690AC5C}");
    w.start("p15:threadingInfo")
        .attr(
            "xmlns:p15",
            "http://schemas.microsoft.com/office/powerpoint/2012/main",
        )
        .attr("timeZoneBias", 0);
    if let Some((author, idx)) = parent {
        w.start("p15:parentCm")
            .attr("authorId", author)
            .attr("idx", idx)
            .end();
    }
    w.end();
    w.end();
    w.end();
    w.end();
}

/// Refuses to go on when the time is up.
fn in_time(scene: &Scene) -> Result<(), Error> {
    match scene.deadline {
        Some(end) if std::time::Instant::now() > end => {
            Err(Error::Invalid("the work took longer than allowed".into()))
        }
        _ => Ok(()),
    }
}

/// Packs the file, unless a part of it has grown beyond the limits: a file
/// that large is a burden for whoever opens it.
fn pack(scene: &Scene, pkg: &Package) -> Result<Vec<u8>, Error> {
    in_time(scene)?;
    let mut total = 0u64;
    let names: Vec<&str> = pkg.names().collect();
    if names.len() > scene.limits.max_entries {
        return Err(Error::Limit {
            what: "parts in the file",
            limit: scene.limits.max_entries as u64,
        });
    }
    for name in names {
        let size = pkg.get(name).map_or(0, |p| p.data.len() as u64);
        total = total.saturating_add(size);
        if size > scene.limits.max_part_bytes || total > scene.limits.max_total_bytes {
            return Err(Error::Limit {
                what: "bytes in the file",
                limit: scene
                    .limits
                    .max_part_bytes
                    .min(scene.limits.max_total_bytes),
            });
        }
    }
    pkg.write()
}

fn slide_name(index: usize) -> String {
    format!("/ppt/slides/slide{}.xml", index + 1)
}

fn layout_name(index: usize) -> String {
    format!("/ppt/slideLayouts/slideLayout{}.xml", index + 1)
}

const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
const NOTES_MASTER: &str = "/ppt/notesMasters/notesMaster1.xml";
const PRESENTATION: &str = "/ppt/presentation.xml";

/// The place of an upright box.
fn place(frame: Rect) -> Transform {
    Transform::new(
        Emu::from_pt(frame.x),
        Emu::from_pt(frame.y),
        Emu::from_pt(frame.w.max(0.0)),
        Emu::from_pt(frame.h.max(0.0)),
    )
}

/// The place of a shape.
fn transform(shape: &Shape) -> Transform {
    Transform {
        rot: angle(shape.rotate),
        flip_h: shape.flip.0,
        flip_v: shape.flip.1,
        ..place(shape.frame)
    }
}

/// A style that takes nothing from the theme but its shadow.
fn write_theme_effect(w: &mut XmlWriter) {
    w.start("p:style");
    for (name, idx) in [
        ("a:lnRef", "0"),
        ("a:fillRef", "0"),
        ("a:effectRef", "3"),
        ("a:fontRef", "none"),
    ] {
        w.start(name).attr("idx", idx).end();
    }
    w.end();
}

fn open_root(tag: &str) -> XmlWriter {
    let mut w = XmlWriter::document();
    w.start(tag)
        .attr("xmlns:a", ns::A)
        .attr("xmlns:r", ns::R)
        .attr("xmlns:p", ns::P);
    w
}

/// The group that every shape tree starts with.
fn tree_start(w: &mut XmlWriter) {
    w.start("p:spTree");
    w.start("p:nvGrpSpPr");
    w.start("p:cNvPr").attr("id", 1).attr("name", "").end();
    w.start("p:cNvGrpSpPr").end();
    w.start("p:nvPr").end();
    w.end();
    w.start("p:grpSpPr");
    w.start("a:xfrm");
    w.start("a:off").attr("x", 0).attr("y", 0).end();
    w.start("a:ext").attr("cx", 0).attr("cy", 0).end();
    w.start("a:chOff").attr("x", 0).attr("y", 0).end();
    w.start("a:chExt").attr("cx", 0).attr("cy", 0).end();
    w.end();
    w.end();
}

fn write_ph(w: &mut XmlWriter, ph: Ph) {
    w.start("p:ph");
    if ph.bare {
        if ph.idx != 0 {
            w.attr("idx", ph.idx);
        }
        w.end();
        return;
    }
    match ph.kind {
        PhKind::Title | PhKind::CenterTitle => {
            w.attr("type", ph.kind.type_name());
        }
        PhKind::Date => {
            w.attr("type", "dt").attr("sz", "half").attr("idx", ph.idx);
        }
        PhKind::Footer | PhKind::SlideNumber => {
            w.attr("type", ph.kind.type_name())
                .attr("sz", "quarter")
                .attr("idx", ph.idx);
        }
        _ => {
            w.attr("type", ph.kind.type_name()).attr("idx", ph.idx);
        }
    }
    w.end();
}

/// The colours of a theme that a colour map passes through.
const ACCENTS: [&str; 8] = [
    "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];

fn write_background(w: &mut XmlWriter, fill: &Fill) {
    w.start("p:bg");
    w.start("p:bgPr");
    fill.write(w);
    w.start("a:effectLst").end();
    w.end();
    w.end();
}

struct Writer<'a> {
    scene: &'a Scene<'a>,
    pkg: Package,
    /// The part of each picture, once it is used.
    media_parts: Vec<Option<String>>,
    clip_parts: Vec<Option<String>>,
    /// The part of each file of subtitles.
    track_parts: std::collections::HashMap<Vec<u8>, String>,
    /// The part of each layout of each slide master.
    layout_parts: Vec<Vec<String>>,
    /// The design of the slide being written.
    design: &'a Design,
    /// The part of the notes master.
    notes_master: String,
    /// The part of every slide of the finished file, in order.
    slide_parts: Vec<String>,
    /// Whether the file is written from nothing, with names that follow
    /// from the order of the slides.
    fresh: bool,
    /// The people who wrote comments.
    authors: Authors,
    /// The same for comments in the newer form.
    people: People,
    /// The number of every slide, as `slide_parts` lists them.
    slide_ids: Vec<u32>,
    /// On the slide being written: the mark of a shape that lines are
    /// attached to, and the number the shape has in the file.
    marks: Vec<(u32, u32)>,
    /// How deep in groups the shape being written lies.
    in_group: usize,
    /// Whether formulas are written as such just now, not in plain text.
    formulas: bool,
}

/// Writes which sound or film a picture stands for, and how it is cut.
fn write_clip(
    w: &mut XmlWriter,
    (link, media): (&str, Option<&str>),
    tracks: &[(String, String)],
    play: &Play,
    marks: &[(String, u32)],
) {
    w.start(if play.video {
        "a:videoFile"
    } else {
        "a:audioFile"
    })
    .attr("r:link", link)
    .end();
    // A film on the web has no more to say.
    let Some(media) = media else { return };
    w.start("p:extLst");
    w.start("p:ext")
        .attr("uri", "{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}");
    w.start("p14:media")
        .attr(
            "xmlns:p14",
            "http://schemas.microsoft.com/office/powerpoint/2010/main",
        )
        .attr("r:embed", media);
    if play.trim != [0, 0] {
        w.start("p14:trim");
        for (name, millis) in [("st", play.trim[0]), ("end", play.trim[1])] {
            if millis > 0 {
                w.attr(name, millis);
            }
        }
        w.end();
    }
    if play.fade != [0, 0] {
        w.start("p14:fade");
        for (name, millis) in [("in", play.fade[0]), ("out", play.fade[1])] {
            if millis > 0 {
                w.attr(name, millis);
            }
        }
        w.end();
    }
    if !marks.is_empty() {
        w.start("p14:bmkLst");
        for (name, time) in marks {
            w.start("p14:bmk")
                .attr("name", name)
                .attr("time", time)
                .end();
        }
        w.end();
    }
    if !tracks.is_empty() {
        w.start("p14:extLst");
        w.start("p:ext")
            .attr("uri", "{3AFAAA56-56D3-431D-BCD4-E75A35582382}");
        w.start("p173:tracksInfo")
            .attr(
                "xmlns:p173",
                "http://schemas.microsoft.com/office/powerpoint/2017/3/main",
            )
            .attr("displayLoc", "media");
        w.start("p173:trackLst");
        for (track, (rel, id)) in play.tracks.iter().zip(tracks) {
            w.start("p173:track")
                .attr("id", id)
                .attr("label", &track.label)
                .attr("lang", &track.lang)
                .attr("r:embed", rel)
                .end();
        }
        w.end();
        w.end();
        w.end();
        w.end();
    }
    w.end();
    w.end();
    w.end();
}

impl Writer<'_> {
    fn media_part(&mut self, index: usize) -> Result<String, Error> {
        if let Some(name) = &self.media_parts[index] {
            return Ok(name.clone());
        }
        let media = &self.scene.media[index];
        let name = self.pkg.free_name(
            "/ppt/media/image",
            &format!(".{}", media.info.format.extension()),
        );
        self.pkg
            .put(&name, media.info.format.content_type(), media.data.clone())?;
        self.media_parts[index] = Some(name.clone());
        Ok(name)
    }

    /// The part a sound or film is in, which is written once.
    fn clip_part(&mut self, index: usize) -> Result<String, Error> {
        if let Some(name) = &self.clip_parts[index] {
            return Ok(name.clone());
        }
        let clip = &self.scene.clips[index];
        let kind = clip.info.kind;
        let name = self
            .pkg
            .free_name("/ppt/media/media", &format!(".{}", kind.extension()));
        self.pkg
            .put(&name, kind.content_type(), clip.data.clone())?;
        self.clip_parts[index] = Some(name.clone());
        Ok(name)
    }

    /// The relationships of a part to a sound or film: the one every
    /// program follows, and the one PowerPoint plays from.
    fn clip_rels(&mut self, part: &str, play: &Play) -> Result<(String, Option<String>), Error> {
        let kind = if play.video {
            ns::rel::VIDEO
        } else {
            ns::rel::AUDIO
        };
        match &play.source {
            Source::Web(address) => Ok((self.pkg.relate_external(part, kind, address), None)),
            Source::File(index) => {
                let name = self.clip_part(*index)?;
                Ok((
                    self.pkg.relate(part, kind, &name),
                    Some(self.pkg.relate(part, ns::rel::MEDIA, &name)),
                ))
            }
        }
    }

    /// The relationships of a part to the subtitles of a film, each with an
    /// identifier of its own.
    fn track_rels(
        &mut self,
        part: &str,
        play: &Play,
        shape: u32,
    ) -> Result<Vec<(String, String)>, Error> {
        let mut out = Vec::new();
        for track in &play.tracks {
            let name = match self.track_parts.get(&track.data) {
                Some(name) => name.clone(),
                None => {
                    let name = self.pkg.free_name("/ppt/media/subtitles", ".vtt");
                    self.pkg.put(&name, ns::ct::SUBTITLES, track.data.clone())?;
                    self.track_parts.insert(track.data.clone(), name.clone());
                    name
                }
            };
            let rel = self.pkg.relate(part, ns::rel::TRACK, &name);
            let id = guid(&[part, &shape.to_string(), &track.lang, "track"]);
            out.push((rel, id));
        }
        Ok(out)
    }

    /// The relationships of a part to a picture: to the picture every program
    /// shows, empty if there is none, and to an SVG.
    fn picture_rels(
        &mut self,
        part: &str,
        media: usize,
        fallback: Option<usize>,
    ) -> Result<(String, Option<String>), Error> {
        let name = self.media_part(media)?;
        let rel = self.pkg.relate(part, ns::rel::IMAGE, &name);
        if self.scene.media[media].info.format != Format::Svg {
            return Ok((rel, None));
        }
        let bitmap = match fallback {
            Some(index) => {
                let name = self.media_part(index)?;
                self.pkg.relate(part, ns::rel::IMAGE, &name)
            }
            None => String::new(),
        };
        Ok((bitmap, Some(rel)))
    }

    fn body(&mut self, text: &Text, part: &str) -> Result<dml::TextBody, Error> {
        let mut body = self.plain_body(text, part);
        for p in &mut body.paragraphs {
            if let Some(dml::Bullet::Picture(id)) = &mut p.props.bullet {
                let media = id.parse().unwrap_or(usize::MAX);
                *id = self.picture_rels(part, media, None)?.0;
            }
        }
        Ok(body)
    }

    fn plain_body(&mut self, text: &Text, part: &str) -> dml::TextBody {
        let pkg = &mut self.pkg;
        let slide_parts = &self.slide_parts;
        let mut link = |target: &LinkTarget, tip: Option<&str>| -> Option<dml::Hyperlink> {
            let (rel_id, action) = match target {
                LinkTarget::Url(url) => (pkg.relate_external(part, ns::rel::HYPERLINK, url), None),
                LinkTarget::Slide(n) => (
                    pkg.relate(part, ns::rel::SLIDE, &slide_parts[*n]),
                    Some("ppaction://hlinksldjump".to_owned()),
                ),
                LinkTarget::Jump(j) => (
                    String::new(),
                    Some(format!("ppaction://hlinkshowjump?jump={j}")),
                ),
            };
            Some(dml::Hyperlink {
                rel_id,
                action,
                tooltip: tip.map(str::to_owned),
            })
        };
        to_body(text, self.formulas, &mut link)
    }

    /// Writes a shape. One with formulas is written twice: for programs
    /// that know formulas on slides, and with plain characters for others.
    fn shape(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        let math = match &shape.kind {
            ShapeKind::Text(t) => t.text.has_math(),
            ShapeKind::Table(t) => t
                .rows
                .iter()
                .flat_map(|(_, cells)| cells)
                .any(|c| c.text.has_math()),
            _ => false,
        };
        if !math {
            return self.one_shape(w, shape, id, part);
        }
        w.start("mc:AlternateContent").attr("xmlns:mc", ns::MC);
        w.start("mc:Choice")
            .attr("xmlns:a14", crate::math::NS_A14)
            .attr("Requires", "a14");
        self.formulas = true;
        let done = self.one_shape(w, shape, id, part);
        self.formulas = false;
        done?;
        w.end();
        w.start("mc:Fallback");
        let plain = crate::equation::in_plain_signs(shape, &self.design.fonts());
        self.one_shape(w, &plain, id, part)?;
        w.end();
        w.end();
        Ok(())
    }

    /// The non-visual properties every shape starts with.
    fn c_nv_pr(&mut self, w: &mut XmlWriter, shape: &Shape, id: u32, part: &str) {
        w.start("p:cNvPr").attr("id", id);
        if shape.named {
            w.attr("name", &shape.name);
        } else {
            w.attr("name", format_args!("{} {id}", shape.name));
        }
        if let Some(alt) = shape.alt.as_deref().filter(|a| !a.is_empty()) {
            w.attr("descr", alt);
        }
        if shape.play().is_some() {
            w.start("a:hlinkClick")
                .attr("r:id", "")
                .attr("action", "ppaction://media")
                .end();
        } else if let Some(target) = &shape.link {
            match target {
                LinkTarget::Url(url) => {
                    let id = self.pkg.relate_external(part, ns::rel::HYPERLINK, url);
                    w.start("a:hlinkClick").attr("r:id", id).end();
                }
                LinkTarget::Slide(n) => {
                    let target = self.slide_parts[*n].clone();
                    let id = self.pkg.relate(part, ns::rel::SLIDE, &target);
                    w.start("a:hlinkClick")
                        .attr("r:id", id)
                        .attr("action", "ppaction://hlinksldjump")
                        .end();
                }
                LinkTarget::Jump(j) => {
                    w.start("a:hlinkClick")
                        .attr("r:id", "")
                        .attr("action", format_args!("ppaction://hlinkshowjump?jump={j}"))
                        .end();
                }
            }
        }
        // A shape with an empty description is one a screen reader passes over.
        if shape.alt.as_deref() == Some("") {
            w.start("a:extLst");
            w.start("a:ext")
                .attr("uri", "{C183D7F6-B498-43B3-948B-1728B52AA6E4}");
            w.start("adec:decorative")
                .attr("xmlns:adec", NS_DECORATIVE)
                .attr("val", 1)
                .end();
            w.end();
            w.end();
        }
        w.end();
    }

    /// Whether the effects are just the shadow of the theme this file carries.
    /// Then the shape refers to it and follows when the theme is changed.
    fn themed(&self, effects: Option<&Effects>) -> bool {
        match (effects, self.design.theme.shadow) {
            (Some(e), Some(theme)) => {
                *e == Effects {
                    shadow: Some(theme),
                    ..Effects::default()
                }
            }
            _ => false,
        }
    }

    fn text_shape(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        t: &TextShape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        let plain_box = t.ph.is_none()
            && t.fill.is_none()
            && t.line.is_none()
            && t.geometry == Geometry::rect();
        w.start("p:sp");
        w.start("p:nvSpPr");
        self.c_nv_pr(w, shape, id, part);
        w.start("p:cNvSpPr");
        if plain_box {
            w.attr("txBox", 1);
        }
        if t.ph.is_some() {
            w.start("a:spLocks").attr("noGrp", 1).end();
        }
        w.end();
        w.start("p:nvPr");
        if let Some(ph) = t.ph {
            write_ph(w, ph);
        }
        w.end();
        w.end();
        let themed = self.themed(t.effects.as_ref());
        let upright = shape.rotate == 0.0 && shape.flip == (false, false);
        let mut props = if t.ph.is_some() && t.inherit_frame && upright {
            ShapeProps {
                fill: t.fill.clone(),
                line: t.line.clone(),
                ..ShapeProps::default()
            }
        } else {
            ShapeProps {
                transform: Some(transform(shape)),
                geometry: Some(t.geometry.clone()),
                fill: t.fill.clone().or(t.ph.is_none().then_some(Fill::None)),
                line: t.line.clone(),
                effects: t.effects.clone().filter(|_| !themed),
            }
        };
        // Where there are only words, it is they that stand in space.
        let bare = |f: &Option<Fill>| matches!(f, None | Some(Fill::None));
        let words = bare(&props.fill) && props.line.as_ref().is_none_or(|l| bare(&l.fill));
        let space = props
            .effects
            .as_mut()
            .and_then(|e| e.space.take_if(|_| words));
        props.write(w, "p:spPr");
        if themed {
            write_theme_effect(w);
        }
        let mut body = self.body(&t.text, part)?;
        // PowerPoint turns the text of a shape that is upside down; turned
        // once more it can be read.
        if shape.flip.1 && !t.text.is_blank() {
            body.props.turn = angle(180.0);
        }
        body.props.space = space;
        body.write(w, "p:txBody");
        w.end();
        Ok(())
    }

    fn picture(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        p: &PictureShape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        let (rel_id, svg_rel_id) = self.picture_rels(part, p.media, p.fallback)?;
        let clip = match &p.play {
            Some(play) => Some((
                self.clip_rels(part, play)?,
                self.track_rels(part, play, id)?,
                play,
            )),
            None => None,
        };
        w.start("p:pic");
        w.start("p:nvPicPr");
        self.c_nv_pr(w, shape, id, part);
        w.start("p:cNvPicPr");
        w.start("a:picLocks").attr("noChangeAspect", 1).end();
        w.end();
        w.start("p:nvPr");
        if let Some(ph) = p.ph {
            write_ph(w, ph);
        }
        if let Some(((link, media), tracks, play)) = clip {
            let marks = shape.clip.as_deref().unwrap_or_default();
            write_clip(w, (&link, media.as_deref()), &tracks, play, marks);
        }
        w.end();
        w.end();
        PictureFill {
            rel_id,
            svg_rel_id,
            crop: p
                .crop
                .map(|c| (c.clamp(0.0, 0.99) * 100_000.0).round() as i32),
            alpha: (p.opacity < 0.999)
                .then(|| (p.opacity.clamp(0.0, 1.0) * 100_000.0).round() as u32),
        }
        .write(w, "p:blipFill");
        let geometry = match p.mask {
            Mask::None => Geometry::rect(),
            Mask::Rounded => crate::layout::rounded(shape.frame, self.design.tokens.radius),
            Mask::Circle => Geometry::Preset("ellipse", Vec::new()),
        };
        let themed = self.themed(p.effects.as_ref());
        ShapeProps {
            transform: Some(transform(shape)),
            geometry: Some(geometry),
            fill: None,
            line: p.line.clone(),
            effects: p.effects.clone().filter(|_| !themed),
        }
        .write(w, "p:spPr");
        if themed {
            write_theme_effect(w);
        }
        w.end();
        Ok(())
    }

    fn frame_start(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        ph: Option<Ph>,
        id: u32,
        part: &str,
    ) {
        w.start("p:graphicFrame");
        w.start("p:nvGraphicFramePr");
        self.c_nv_pr(w, shape, id, part);
        w.start("p:cNvGraphicFramePr");
        w.start("a:graphicFrameLocks");
        // What lies in a group cannot say that it must not be grouped.
        if self.in_group == 0 {
            w.attr("noGrp", 1);
        }
        w.end();
        w.end();
        w.start("p:nvPr");
        if let Some(ph) = ph {
            write_ph(w, ph);
        }
        w.end();
        w.end();
        Transform::new(
            Emu::from_pt(shape.frame.x),
            Emu::from_pt(shape.frame.y),
            Emu::from_pt(shape.frame.w),
            Emu::from_pt(shape.frame.h),
        )
        .write(w, "p:xfrm");
    }

    fn table(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        t: &TableShape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        let anchor = |a: VAlign| match a {
            VAlign::Top => "t",
            VAlign::Middle => "ctr",
            VAlign::Bottom => "b",
        };
        let rows = t
            .rows
            .iter()
            .map(|(height, cells)| {
                let cells = cells
                    .iter()
                    .map(|cell| {
                        let mut text = self.body(&cell.text, part)?;
                        text.props = dml::BodyProps::default();
                        Ok(dml_table::Cell {
                            text,
                            col_span: cell.colspan,
                            row_span: cell.rowspan,
                            merged_across: cell.merged_across,
                            merged_down: cell.merged_down,
                            margins: Some(cell.text.insets.map(Emu::from_pt)),
                            anchor: Some(anchor(cell.text.anchor)),
                            fill: cell.fill.clone(),
                            borders: cell.borders.clone(),
                        })
                    })
                    .collect::<Result<_, Error>>()?;
                Ok(dml_table::Row {
                    height: Emu::from_pt(*height),
                    cells,
                })
            })
            .collect::<Result<_, Error>>()?;
        let table = dml_table::Table {
            columns: t.columns.iter().map(|c| Emu::from_pt(*c)).collect(),
            rows,
            first_row: t.header,
            last_row: t.footer,
            effects: shape.finish.clone(),
            ..dml_table::Table::default()
        };
        self.frame_start(w, shape, t.ph, id, part);
        w.start("a:graphic");
        w.start("a:graphicData").attr("uri", dml_table::GRAPHIC_URI);
        table.write(w);
        w.end();
        w.end();
        w.end();
        Ok(())
    }

    fn one_shape(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        match &shape.kind {
            ShapeKind::Text(t) => self.text_shape(w, shape, t, id, part)?,
            ShapeKind::Picture(p) => self.picture(w, shape, p, id, part)?,
            ShapeKind::Table(t) => self.table(w, shape, t, id, part)?,
            ShapeKind::Chart(chart, ph) => {
                let chart_part = chart.add_to(&mut self.pkg, "/ppt")?;
                let rel = self.pkg.relate(part, ns::rel::CHART, &chart_part);
                self.frame_start(w, shape, *ph, id, part);
                w.start("a:graphic");
                w.start("a:graphicData")
                    .attr("uri", kheru_ooxml::chart::GRAPHIC_URI);
                kheru_ooxml::chart::write_reference(w, &rel);
                w.end();
                w.end();
                w.end();
            }
            ShapeKind::Line {
                line,
                preset,
                flip_h,
                flip_v,
                bend,
                ends,
            } => {
                w.start("p:cxnSp");
                w.start("p:nvCxnSpPr");
                self.c_nv_pr(w, shape, id, part);
                w.start("p:cNvCxnSpPr");
                // The shapes the line is attached to, and where.
                for (tag, end) in [("a:stCxn", ends[0]), ("a:endCxn", ends[1])] {
                    if let Some((mark, site)) = end
                        && let Some((_, to)) = self.marks.iter().find(|(m, _)| *m == mark)
                    {
                        w.start(tag).attr("id", *to).attr("idx", site).end();
                    }
                }
                w.end();
                w.start("p:nvPr").end();
                w.end();
                ShapeProps {
                    transform: Some(Transform {
                        flip_h: *flip_h,
                        flip_v: *flip_v,
                        ..transform(shape)
                    }),
                    geometry: Some(Geometry::Preset(
                        preset,
                        bend.map(|b| ("adj1", b)).into_iter().collect(),
                    )),
                    fill: None,
                    line: Some((**line).clone()),
                    effects: shape.finish.clone(),
                }
                .write(w, "p:spPr");
                w.end();
            }
            ShapeKind::Group(_) => {}
        }
        Ok(())
    }

    /// Writes shapes in their order, groups with what they hold. Every
    /// shape takes the next number.
    fn shapes(
        &mut self,
        w: &mut XmlWriter,
        shapes: &[Shape],
        next: &mut u32,
        part: &str,
    ) -> Result<(), Error> {
        for shape in shapes {
            let id = *next;
            *next += 1;
            let ShapeKind::Group(inner) = &shape.kind else {
                self.shape(w, shape, id, part)?;
                continue;
            };
            if let Some(chart) = &shape.chart {
                let chart_part = chart.add_to(&mut self.pkg, "/ppt")?;
                let rel = self.pkg.relate(part, chartex::REL, &chart_part);
                w.start("mc:AlternateContent").attr("xmlns:mc", ns::MC);
                w.start("mc:Choice")
                    .attr("xmlns:cx1", chartex::NS_NEEDED)
                    .attr("Requires", "cx1");
                self.frame_start(w, shape, None, id, part);
                w.start("a:graphic");
                w.start("a:graphicData").attr("uri", chartex::NS_CX);
                chartex::write_reference(w, &rel);
                w.end();
                w.end();
                w.end();
                w.end();
                w.start("mc:Fallback");
            }
            w.start("p:grpSp");
            w.start("p:nvGrpSpPr");
            self.c_nv_pr(w, shape, id, part);
            w.start("p:cNvGrpSpPr").end();
            w.start("p:nvPr");
            if let Some(origin) = &shape.origin {
                let rel = origin.add_to(&mut self.pkg, part)?;
                w.start("p:custDataLst");
                w.start("p:tags").attr("r:id", rel).end();
                w.end();
            }
            w.end();
            w.end();
            // What the group holds keeps its place on the slide: the
            // group's own measure is the slide's.
            let frame = transform(shape);
            w.start("p:grpSpPr");
            w.start("a:xfrm");
            if frame.rot != 0 {
                w.attr("rot", frame.rot);
            }
            for (off, ext) in [("a:off", "a:ext"), ("a:chOff", "a:chExt")] {
                w.start(off).attr("x", frame.x.0).attr("y", frame.y.0).end();
                w.start(ext)
                    .attr("cx", frame.w.0)
                    .attr("cy", frame.h.0)
                    .end();
            }
            w.end();
            if let Some(effects) = &shape.finish {
                effects.write(w);
            }
            w.end();
            self.in_group += 1;
            let done = self.shapes(w, inner, next, part);
            self.in_group -= 1;
            done?;
            w.end();
            if shape.chart.is_some() {
                w.end();
                w.end();
            }
        }
        Ok(())
    }

    /// What the footers of the slides say; empty if there are none.
    fn footer_text(&self) -> String {
        let shapes = self.scene.slides.iter().flat_map(|s| &s.shapes);
        let mut texts = shapes.filter_map(|s| match &s.kind {
            ShapeKind::Text(t) if t.ph.is_some_and(|p| p.kind == PhKind::Footer) => Some(&t.text),
            _ => None,
        });
        texts.next().map(Text::plain).unwrap_or_default()
    }

    /// A placeholder of a layout, or of the master where there is none, with
    /// the text that invites typing.
    fn ph_def(&mut self, w: &mut XmlWriter, def: &PhDef, id: u32, layout: Option<usize>) {
        let master = layout.is_none();
        let design = self.scene.design;
        let ground = match layout {
            Some(i) => design.rgb(&design.background(i)),
            None => design.slot(SchemeColor::Bg1),
        };
        let solid = |level| design.solid_level(level, ground);
        let prompt = match def.ph.kind {
            PhKind::Title | PhKind::CenterTitle => "Click to add a title",
            PhKind::SubTitle => "Click to add a subtitle",
            PhKind::Body => "Click to add text",
            PhKind::Picture => "Picture",
            PhKind::Chart => "Chart",
            PhKind::Table => "Table",
            // PowerPoint puts the text of the footer here as well when it is
            // set for all slides, and LibreOffice takes the look of the
            // footers of the slides from it.
            PhKind::Footer => &self.footer_text(),
            PhKind::Date | PhKind::SlideNumber => "",
        };
        w.start("p:sp");
        w.start("p:nvSpPr");
        w.start("p:cNvPr")
            .attr("id", id)
            .attr("name", format_args!("{} {id}", def.name))
            .end();
        w.start("p:cNvSpPr");
        w.start("a:spLocks").attr("noGrp", 1).end();
        w.end();
        w.start("p:nvPr");
        write_ph(w, def.ph);
        w.end();
        w.end();
        ShapeProps {
            transform: Some(place(def.frame)),
            geometry: Some(Geometry::rect()),
            ..ShapeProps::default()
        }
        .write(w, "p:spPr");
        let anchor = match def.anchor {
            VAlign::Top => "t",
            VAlign::Middle => "ctr",
            VAlign::Bottom => "b",
        };
        let text_kind = matches!(
            def.ph.kind,
            PhKind::Title | PhKind::CenterTitle | PhKind::SubTitle | PhKind::Body
        );
        let field = match def.ph.kind {
            PhKind::SlideNumber => Some("slidenum"),
            _ => None,
        };
        let mut runs = Vec::new();
        if let Some(f) = field {
            runs.push(dml::Run::Field(f, dml::RunProps::default(), "‹#›".into()));
        } else if !prompt.is_empty() {
            runs.push(dml::Run::Text(dml::RunProps::default(), prompt.to_owned()));
        }
        dml::TextBody {
            props: dml::BodyProps {
                insets: Some(def.insets.map(Emu::from_pt)),
                anchor: Some(anchor),
                wrap: Some(true),
                autofit: Some(if text_kind {
                    dml::Autofit::Shrink(100_000, 0)
                } else {
                    dml::Autofit::None
                }),
                ..dml::BodyProps::default()
            },
            // The title and body of the master take their levels from the
            // master's text styles; everything else carries its own.
            list_style: if master && text_kind {
                Vec::new()
            } else {
                def.levels.iter().map(|l| level_props(&solid(l))).collect()
            },
            paragraphs: vec![dml::Paragraph {
                runs,
                ..dml::Paragraph::default()
            }],
        }
        .write(w, "p:txBody");
        w.end();
    }

    fn clr_map(&self, w: &mut XmlWriter) {
        w.start("p:clrMap")
            .attr("bg1", "lt1")
            .attr("tx1", "dk1")
            .attr("bg2", "lt2")
            .attr("tx2", "dk2");
        for name in ACCENTS {
            w.attr(name, name);
        }
        w.end();
    }

    fn master(&mut self) -> Result<(), Error> {
        let design = self.scene.design;
        let mut w = open_root("p:sldMaster");
        w.start("p:cSld");
        write_background(&mut w, &Fill::Solid(Color::scheme(SchemeColor::Bg1)));
        tree_start(&mut w);
        for (id, def) in (2..).zip(
            [&design.title, &design.body]
                .into_iter()
                .chain(&design.footers),
        ) {
            self.ph_def(&mut w, def, id, None);
        }
        w.end();
        w.end();
        self.clr_map(&mut w);
        w.start("p:sldLayoutIdLst");
        for i in 0..design.layouts.len() {
            let rel = self
                .pkg
                .relate(MASTER, ns::rel::SLIDE_LAYOUT, &layout_name(i));
            w.start("p:sldLayoutId")
                .attr("id", 2_147_483_649u32 + i as u32)
                .attr("r:id", rel)
                .end();
        }
        w.end();
        let ground = design.slot(SchemeColor::Bg1);
        let solid = |level| design.solid_level(level, ground);
        w.start("p:txStyles");
        w.start("p:titleStyle");
        dml::write_levels(&mut w, &[level_props(&solid(design.title.level(0)))]);
        w.end();
        w.start("p:bodyStyle");
        dml::write_levels(
            &mut w,
            &design
                .body
                .levels
                .iter()
                .map(|l| level_props(&solid(l)))
                .collect::<Vec<_>>(),
        );
        w.end();
        w.start("p:otherStyle");
        dml::write_levels(&mut w, &vec![level_props(&design.other); 9]);
        w.end();
        w.end();
        self.pkg
            .relate(MASTER, ns::rel::THEME, "/ppt/theme/theme1.xml");
        self.pkg.put_xml(MASTER, CT_MASTER, w.finish())
    }

    fn layout(&mut self, index: usize, def: &LayoutDef) -> Result<(), Error> {
        let part = layout_name(index);
        let design = self.scene.design;
        let mut w = open_root("p:sldLayout");
        if !def.type_attr.is_empty() {
            w.attr("type", def.type_attr);
        }
        w.attr("preserve", 1);
        w.start("p:cSld").attr("name", &def.name);
        if let Some(bg) = def.background {
            write_background(&mut w, &Fill::Solid(bg));
        }
        tree_start(&mut w);
        let mut id = 2;
        for shape in &def.decor {
            self.shape(&mut w, shape, id, &part)?;
            id += 1;
        }
        for ph in &def.placeholders {
            self.ph_def(&mut w, ph, id, Some(index));
            id += 1;
        }
        if def.footer {
            for ph in &design.footers {
                self.ph_def(&mut w, ph, id, Some(index));
                id += 1;
            }
        }
        w.end();
        w.end();
        w.start("p:clrMapOvr");
        w.start("a:masterClrMapping").end();
        w.end();
        self.pkg.relate(&part, ns::rel::SLIDE_MASTER, MASTER);
        self.pkg.put_xml(&part, CT_LAYOUT, w.finish())
    }

    fn slide(
        &mut self,
        index: usize,
        slide: &SceneSlide,
        has_notes_master: bool,
    ) -> Result<(), Error> {
        let part = self.slide_parts[index].clone();
        self.design = self.scene.design.master(slide.master);
        // The layout comes first, so that it is the slide's first relationship.
        self.pkg.relate(
            &part,
            ns::rel::SLIDE_LAYOUT,
            &self.layout_parts[slide.master][slide.layout].clone(),
        );
        let mut w = open_root("p:sld");
        if slide.hidden {
            w.attr("show", 0);
        }
        if slide.bare {
            w.attr("showMasterSp", 0);
        }
        w.start("p:cSld");
        if let Some(media) = slide.background_picture {
            let (rel_id, svg_rel_id) = self.picture_rels(&part, media, slide.background_bitmap)?;
            let info = self.scene.media[media].info;
            let size = self.scene.design.size;
            let (aspect, frame) = (
                f64::from(info.width) / f64::from(info.height),
                size.width / size.height,
            );
            let crop = if frame > aspect {
                let cut = ((1.0 - aspect / frame) / 2.0 * 100_000.0).round() as i32;
                [0, cut, 0, cut]
            } else {
                let cut = ((1.0 - frame / aspect) / 2.0 * 100_000.0).round() as i32;
                [cut, 0, cut, 0]
            };
            write_background(
                &mut w,
                &Fill::Picture(PictureFill {
                    rel_id,
                    svg_rel_id,
                    crop,
                    alpha: None,
                }),
            );
        } else if let Some(bg) = &slide.background {
            write_background(&mut w, bg);
        }
        tree_start(&mut w);
        self.marks.clear();
        let mut marks = Vec::new();
        number(&slide.shapes, &mut 2, &mut marks);
        self.marks = marks;
        self.shapes(&mut w, &slide.shapes, &mut 2, &part)?;
        w.end();
        w.end();
        w.start("p:clrMapOvr");
        if slide.turned {
            w.start("a:overrideClrMapping");
            let design = self.design.of_slide(slide.layout, true);
            for (slot, name) in [
                (SchemeColor::Bg1, "bg1"),
                (SchemeColor::Tx1, "tx1"),
                (SchemeColor::Bg2, "bg2"),
                (SchemeColor::Tx2, "tx2"),
            ] {
                let to = design.color_map.iter().find(|(from, _)| *from == slot);
                w.attr(name, to.map_or(slot, |(_, to)| *to).name());
            }
            for name in ACCENTS {
                let to = design
                    .color_map
                    .iter()
                    .find(|(from, _)| from.name() == name);
                w.attr(name, to.map_or(name, |(_, to)| to.name()));
            }
            w.end();
        } else {
            w.start("a:masterClrMapping").end();
        }
        w.end();
        let mut sounds = crate::motion::Sounds::new();
        for clip in crate::motion::heard(slide.transition.as_ref(), &slide.shapes) {
            let name = self.clip_part(clip)?;
            sounds.insert(clip, self.pkg.relate(&part, ns::rel::AUDIO, &name));
        }
        if let Some(t) = &slide.transition {
            crate::motion::write_transition(&mut w, t, &sounds);
        }
        // The shapes that lie on the slide itself, with their numbers: a
        // group counts as one, and takes a number for each shape in it.
        let mut targets = Vec::new();
        let mut next = 2;
        for shape in &slide.shapes {
            targets.push((next, shape));
            number(std::slice::from_ref(shape), &mut next, &mut Vec::new());
        }
        crate::timeline::write_timing(&mut w, &targets, &sounds);
        self.pkg.put_xml(&part, CT_SLIDE, w.finish())?;

        if let Some(notes) = slide.notes.as_ref().filter(|_| has_notes_master) {
            let notes_part = if self.fresh {
                format!("/ppt/notesSlides/notesSlide{}.xml", index + 1)
            } else {
                self.pkg.free_name("/ppt/notesSlides/notesSlide", ".xml")
            };
            self.notes_slide(&part, &notes_part, notes)?;
        }
        self.comments(&part, index, &slide.comments)
    }

    /// Writes comments, each followed by its answers.
    fn comment_list(
        &mut self,
        w: &mut XmlWriter,
        comments: &[Comment],
        declare: bool,
    ) -> Result<(), Error> {
        for c in comments {
            let own = self.authors.sign(&c.remark)?;
            write_comment(w, &c.remark, own, c.at, None, declare);
            for reply in &c.replies {
                let signed = self.authors.sign(reply)?;
                write_comment(w, reply, signed, c.at, Some(own), declare);
            }
        }
        Ok(())
    }

    /// Writes the comments of a slide as a part of their own, or adds them
    /// to the comments the slide has.
    fn comments(&mut self, part: &str, index: usize, comments: &[Comment]) -> Result<(), Error> {
        if comments.is_empty() {
            return Ok(());
        }
        if self.scene.newer_comments {
            return self.newer_comments(part, comments);
        }
        let limits = self.scene.limits;
        let old = self
            .pkg
            .targets_by_type(part, ns::rel::COMMENTS)
            .into_iter()
            .find(|n| {
                self.pkg
                    .get(n)
                    .is_some_and(|p| p.content_type == CT_COMMENTS)
            });
        if let Some(name) = old {
            let mut root = self.pkg.xml(&name, limits)?;
            if !root.is(ns::P, "cmLst") {
                return Err(Error::Package(format!("{name} is not a list of comments")));
            }
            // Every new comment names its namespace itself, whatever the
            // old list calls it.
            let mut w = XmlWriter::document();
            w.start("p:cmLst").attr("xmlns:p", ns::P);
            self.comment_list(&mut w, comments, true)?;
            let added = kheru_ooxml::xml::parse(w.finish().as_bytes(), limits)?;
            root.children.extend(added.children);
            self.pkg.put_xml(&name, CT_COMMENTS, root.to_document())?;
            return Ok(());
        }
        let name = if self.fresh {
            format!("/ppt/comments/comment{}.xml", index + 1)
        } else {
            self.pkg.free_name("/ppt/comments/comment", ".xml")
        };
        let mut w = open_root("p:cmLst");
        self.comment_list(&mut w, comments, false)?;
        self.pkg.put_xml(&name, CT_COMMENTS, w.finish())?;
        self.pkg.relate(part, ns::rel::COMMENTS, &name);
        Ok(())
    }

    /// Writes the comments of a slide in the form PowerPoint writes since
    /// 2021: each belongs to the slide by its numbers.
    fn newer_comments(&mut self, part: &str, comments: &[Comment]) -> Result<(), Error> {
        let limits = self.scene.limits;
        self.read_people()?;
        let mut slide = self.pkg.xml(part, limits)?;
        let mut created = None;
        slide.walk(&mut |e| {
            if created.is_none() && e.local() == "creationId" && e.ns.as_ref() == NS_P14 {
                created = e.attr("val").and_then(|v| v.parse::<u32>().ok());
            }
        });
        let at = self.slide_parts.iter().position(|p| p == part);
        let number = at
            .and_then(|i| self.slide_ids.get(i))
            .copied()
            .unwrap_or(256);
        let mut w = XmlWriter::document();
        w.start("p188:cmLst");
        for (name, uri) in [
            ("xmlns:a", ns::A),
            ("xmlns:r", ns::R),
            ("xmlns:p188", NS_P188),
        ] {
            w.attr(name, uri);
        }
        for c in comments {
            w.start("p188:cm");
            self.people.sign(&mut w, &c.remark)?;
            if c.settled {
                w.attr("status", "resolved");
            }
            for (name, uri) in [("xmlns:a", ns::A), ("xmlns:p188", NS_P188)] {
                w.attr(name, uri);
            }
            w.start("pc:sldMkLst").attr(
                "xmlns:pc",
                "http://schemas.microsoft.com/office/powerpoint/2013/main/command",
            );
            w.start("pc:docMk").end();
            w.start("pc:sldMk")
                .attr("cId", created.unwrap_or(0))
                .attr("sldId", number)
                .end();
            w.end();
            if c.placed {
                w.start("p188:pos")
                    .attr("x", Emu::from_pt(c.at.0))
                    .attr("y", Emu::from_pt(c.at.1))
                    .end();
            }
            if !c.replies.is_empty() {
                w.start("p188:replyLst");
                for r in &c.replies {
                    w.start("p188:reply");
                    self.people.sign(&mut w, r)?;
                    newer_text(&mut w, &r.text);
                    w.end();
                }
                w.end();
            }
            newer_text(&mut w, &c.remark.text);
            w.end();
        }
        let xml = w.finish();
        let old = self
            .pkg
            .targets_by_type(part, REL_MODERN_COMMENTS)
            .into_iter()
            .find(|n| {
                self.pkg
                    .get(n)
                    .is_some_and(|p| p.content_type == CT_MODERN_COMMENTS)
            });
        if let Some(name) = old {
            let mut root = self.pkg.xml(&name, limits)?;
            if root.local() != "cmLst" {
                return Err(Error::Package(format!("{name} is not a list of comments")));
            }
            let added = kheru_ooxml::xml::parse(xml.as_bytes(), limits)?;
            root.children.extend(added.children);
            self.pkg
                .put_xml(&name, CT_MODERN_COMMENTS, root.to_document())?;
            return Ok(());
        }
        let name = self.pkg.free_name("/ppt/comments/modernComment", ".xml");
        self.pkg.put_xml(&name, CT_MODERN_COMMENTS, xml)?;
        let id = self.pkg.relate(part, REL_MODERN_COMMENTS, &name);
        // The slide says itself where its comments are.
        let mut w = XmlWriter::document();
        w.start("p:ext")
            .attr("xmlns:p", ns::P)
            .attr("uri", "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}");
        w.start("p188:commentRel")
            .attr("xmlns:p188", NS_P188)
            .attr("xmlns:r", ns::R)
            .attr("r:id", id)
            .end();
        w.end();
        let ext = kheru_ooxml::xml::parse(w.finish().as_bytes(), limits)?;
        if slide.child(ns::P, "extLst").is_none() {
            let prefix = slide.name.rsplit_once(':').map_or("", |(p, _)| p);
            let colon = if prefix.is_empty() { "" } else { ":" };
            let list = Element::new(&format!("{prefix}{colon}extLst"), ns::P);
            slide.children.push(Node::Element(list));
        }
        if let Some(list) = slide.child_mut(ns::P, "extLst") {
            list.children.push(Node::Element(ext));
        }
        self.pkg.put_xml(part, CT_SLIDE, slide.to_document())
    }

    /// The part that lists the people who wrote comments in the newer form.
    fn people_part(&self) -> Option<String> {
        let presentation = self
            .pkg
            .targets_by_type(ROOT, ns::rel::OFFICE_DOCUMENT)
            .into_iter()
            .next()?;
        self.pkg
            .targets_by_type(&presentation, REL_PEOPLE)
            .into_iter()
            .find(|n| self.pkg.get(n).is_some_and(|p| p.content_type == CT_PEOPLE))
    }

    fn read_people(&mut self) -> Result<(), Error> {
        if self.people.read {
            return Ok(());
        }
        self.people.read = true;
        let written: Vec<String> = self
            .pkg
            .names()
            .filter(|n| {
                self.pkg
                    .get(n)
                    .is_some_and(|p| p.content_type.eq_ignore_ascii_case(CT_MODERN_COMMENTS))
            })
            .map(|n| n.to_string())
            .collect();
        for name in written {
            // One that cannot be read has no numbers anybody could meet.
            let Ok(root) = self.pkg.xml(&name, self.scene.limits) else {
                continue;
            };
            root.walk(&mut |e| {
                if matches!(e.local(), "cm" | "reply")
                    && let Some(id) = e.attr("id")
                {
                    self.people.taken.insert(id.to_uppercase());
                }
            });
        }
        let Some(name) = self.people_part() else {
            return Ok(());
        };
        let root = self.pkg.xml(&name, self.scene.limits)?;
        for e in root.elements().filter(|e| e.local() == "author") {
            if self.people.list.len() >= MAX_AUTHORS {
                return Err(Error::Package(format!(
                    "{name} names more than {MAX_AUTHORS} people"
                )));
            }
            if let (Some(id), Some(name)) = (e.attr("id"), e.attr("name")) {
                self.people.list.push(Person {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    initials: String::new(),
                    known: true,
                });
            }
        }
        Ok(())
    }

    /// Writes the people who are new among those who wrote comments.
    fn write_people(&mut self, presentation: &str) -> Result<(), Error> {
        if self.people.list.iter().all(|p| p.known) {
            return Ok(());
        }
        let limits = self.scene.limits;
        let mut w = XmlWriter::document();
        w.start("p188:authorLst").attr("xmlns:p188", NS_P188);
        for p in self.people.list.iter().filter(|p| !p.known) {
            w.start("p188:author")
                .attr("xmlns:p188", NS_P188)
                .attr("id", &p.id)
                .attr("name", &p.name)
                .attr("initials", &p.initials)
                .attr("userId", &p.name)
                .attr("providerId", "None")
                .end();
        }
        let xml = w.finish();
        if let Some(name) = self.people_part() {
            let mut root = self.pkg.xml(&name, limits)?;
            let added = kheru_ooxml::xml::parse(xml.as_bytes(), limits)?;
            root.children.extend(added.children);
            return self.pkg.put_xml(&name, CT_PEOPLE, root.to_document());
        }
        let name = if self.pkg.contains("/ppt/authors.xml") {
            self.pkg.free_name("/ppt/authors", ".xml")
        } else {
            "/ppt/authors.xml".to_owned()
        };
        self.pkg.put_xml(&name, CT_PEOPLE, xml)?;
        self.pkg.relate(presentation, REL_PEOPLE, &name);
        Ok(())
    }

    /// Writes the list of the people who wrote comments, if any comment
    /// was written: into the list the file has, or as a new part.
    fn comment_authors(&mut self, presentation: &str) -> Result<(), Error> {
        self.write_people(presentation)?;
        if !self.authors.used {
            return Ok(());
        }
        let limits = self.scene.limits;
        let old = self
            .pkg
            .targets_by_type(presentation, ns::rel::COMMENT_AUTHORS)
            .into_iter()
            .find(|n| {
                self.pkg
                    .get(n)
                    .is_some_and(|p| p.content_type == CT_COMMENT_AUTHORS)
            });
        let entry = |w: &mut XmlWriter, a: &Author, at: usize, declare: bool| {
            w.start("p:cmAuthor");
            if declare {
                w.attr("xmlns:p", ns::P);
            }
            w.attr("id", a.id)
                .attr("name", &a.name)
                .attr("initials", &a.initials)
                .attr("lastIdx", a.last)
                .attr("clrIdx", at % 10)
                .end();
        };
        if let Some(name) = old {
            let mut root = self.pkg.xml(&name, limits)?;
            for e in root.elements_mut().filter(|e| e.is(ns::P, "cmAuthor")) {
                let id = e.attr("id").and_then(|v| v.parse::<u32>().ok());
                if let Some(a) = self
                    .authors
                    .list
                    .iter()
                    .find(|a| Some(a.id) == id && a.known)
                {
                    e.set_attr("lastIdx", a.last.to_string());
                }
            }
            let mut w = XmlWriter::document();
            w.start("p:cmAuthorLst").attr("xmlns:p", ns::P);
            for (at, a) in self
                .authors
                .list
                .iter()
                .enumerate()
                .filter(|(_, a)| !a.known)
            {
                entry(&mut w, a, at, true);
            }
            let added = kheru_ooxml::xml::parse(w.finish().as_bytes(), limits)?;
            root.children.extend(added.children);
            return self
                .pkg
                .put_xml(&name, CT_COMMENT_AUTHORS, root.to_document());
        }
        // The usual name, unless the file uses it for something else.
        let name = if self.fresh || !self.pkg.contains("/ppt/commentAuthors.xml") {
            "/ppt/commentAuthors.xml".to_owned()
        } else {
            self.pkg.free_name("/ppt/commentAuthors", ".xml")
        };
        let mut w = open_root("p:cmAuthorLst");
        for (at, a) in self.authors.list.iter().enumerate() {
            entry(&mut w, a, at, false);
        }
        self.pkg.put_xml(&name, CT_COMMENT_AUTHORS, w.finish())?;
        self.pkg
            .relate(presentation, ns::rel::COMMENT_AUTHORS, &name);
        Ok(())
    }

    /// Writes the speaker notes of a slide as a part of their own.
    fn notes_slide(&mut self, part: &str, notes_part: &str, notes: &Text) -> Result<(), Error> {
        let mut w = open_root("p:notes");
        w.start("p:cSld");
        tree_start(&mut w);
        w.start("p:sp");
        w.start("p:nvSpPr");
        w.start("p:cNvPr")
            .attr("id", 2)
            .attr("name", "Slide Image 2")
            .end();
        w.start("p:cNvSpPr");
        w.start("a:spLocks")
            .attr("noGrp", 1)
            .attr("noRot", 1)
            .attr("noChangeAspect", 1)
            .end();
        w.end();
        w.start("p:nvPr");
        w.start("p:ph").attr("type", "sldImg").end();
        w.end();
        w.end();
        w.start("p:spPr").end();
        w.end();
        w.start("p:sp");
        w.start("p:nvSpPr");
        w.start("p:cNvPr")
            .attr("id", 3)
            .attr("name", "Notes 3")
            .end();
        w.start("p:cNvSpPr");
        w.start("a:spLocks").attr("noGrp", 1).end();
        w.end();
        w.start("p:nvPr");
        w.start("p:ph").attr("type", "body").attr("idx", 1).end();
        w.end();
        w.end();
        w.start("p:spPr").end();
        let mut body = self.body(notes, notes_part)?;
        body.props = dml::BodyProps::default();
        body.write(&mut w, "p:txBody");
        w.end();
        w.end();
        w.end();
        w.start("p:clrMapOvr");
        w.start("a:masterClrMapping").end();
        w.end();
        self.pkg.relate(
            notes_part,
            ns::rel::NOTES_MASTER,
            &self.notes_master.clone(),
        );
        self.pkg.relate(notes_part, ns::rel::SLIDE, part);
        self.pkg.put_xml(notes_part, CT_NOTES, w.finish())?;
        self.pkg.relate(part, ns::rel::NOTES_SLIDE, notes_part);
        Ok(())
    }

    fn notes_master(&mut self) -> Result<(), Error> {
        let name = self.notes_master.clone();
        let theme_name = self.pkg.free_name("/ppt/theme/theme", ".xml");
        let mut w = open_root("p:notesMaster");
        w.start("p:cSld");
        write_background(&mut w, &Fill::Solid(Color::scheme(SchemeColor::Bg1)));
        tree_start(&mut w);
        let frame = |w: &mut XmlWriter, r: Rect| {
            ShapeProps {
                transform: Some(place(r)),
                geometry: Some(Geometry::rect()),
                ..ShapeProps::default()
            }
            .write(w, "p:spPr");
        };
        // A page of 7.5 by 10 inches: the slide on top, the notes below.
        let size = self.scene.design.size;
        let image_w = 432.0;
        let image_h = image_w * size.height / size.width;
        w.start("p:sp");
        w.start("p:nvSpPr");
        w.start("p:cNvPr")
            .attr("id", 2)
            .attr("name", "Slide Image 2")
            .end();
        w.start("p:cNvSpPr");
        w.start("a:spLocks")
            .attr("noGrp", 1)
            .attr("noRot", 1)
            .attr("noChangeAspect", 1)
            .end();
        w.end();
        w.start("p:nvPr");
        w.start("p:ph").attr("type", "sldImg").attr("idx", 2).end();
        w.end();
        w.end();
        w.start("p:spPr");
        place(Rect::new(54.0, 54.0, image_w, image_h)).write(&mut w, "a:xfrm");
        Geometry::rect().write(&mut w);
        Fill::None.write(&mut w);
        Line::solid(Color::rgb(0, 0, 0), Emu(12_700)).write(&mut w, "a:ln");
        w.end();
        w.end();
        w.start("p:sp");
        w.start("p:nvSpPr");
        w.start("p:cNvPr")
            .attr("id", 3)
            .attr("name", "Notes 3")
            .end();
        w.start("p:cNvSpPr");
        w.start("a:spLocks").attr("noGrp", 1).end();
        w.end();
        w.start("p:nvPr");
        w.start("p:ph")
            .attr("type", "body")
            .attr("sz", "quarter")
            .attr("idx", 3)
            .end();
        w.end();
        w.end();
        frame(
            &mut w,
            Rect::new(
                54.0,
                54.0 + image_h + 24.0,
                432.0,
                (720.0 - 54.0 - image_h - 24.0 - 54.0).max(100.0),
            ),
        );
        dml::TextBody {
            props: dml::BodyProps {
                wrap: Some(true),
                ..dml::BodyProps::default()
            },
            list_style: Vec::new(),
            paragraphs: vec![dml::Paragraph::plain("Notes")],
        }
        .write(&mut w, "p:txBody");
        w.end();
        w.end();
        w.end();
        w.start("p:clrMap")
            .attr("bg1", "lt1")
            .attr("tx1", "dk1")
            .attr("bg2", "lt2")
            .attr("tx2", "dk2");
        for name in [
            "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
        ] {
            w.attr(name, name);
        }
        w.end();
        w.start("p:notesStyle");
        let note_level = dml::ParaProps {
            default_run: Some(dml::RunProps {
                size: Some(1200),
                fill: Some(Fill::Solid(Color::scheme(SchemeColor::Tx1))),
                latin: Some("+mn-lt".into()),
                ..dml::RunProps::default()
            }),
            ..dml::ParaProps::default()
        };
        dml::write_levels(&mut w, &vec![note_level; 9]);
        w.end();
        // Notes are printed on white whatever the slides look like.
        let mut theme = self.scene.design.theme.clone();
        if self.scene.design.dark {
            std::mem::swap(&mut theme.colors.dk1, &mut theme.colors.lt1);
            std::mem::swap(&mut theme.colors.dk2, &mut theme.colors.lt2);
        }
        self.pkg
            .put_xml(&theme_name, ns::ct::THEME, theme.to_xml())?;
        self.pkg.relate(&name, ns::rel::THEME, &theme_name);
        self.pkg.put_xml(&name, CT_NOTES_MASTER, w.finish())
    }

    fn presentation(&mut self, has_notes: bool) -> Result<(), Error> {
        let scene = self.scene;
        let design = scene.design;
        let mut w = open_root("p:presentation");
        w.attr("saveSubsetFonts", 1).attr("autoCompressPictures", 0);
        let master = self.pkg.relate(PRESENTATION, ns::rel::SLIDE_MASTER, MASTER);
        w.start("p:sldMasterIdLst");
        w.start("p:sldMasterId")
            .attr("id", 2_147_483_648u32)
            .attr("r:id", master)
            .end();
        w.end();
        if has_notes {
            let rel = self
                .pkg
                .relate(PRESENTATION, ns::rel::NOTES_MASTER, NOTES_MASTER);
            self.notes_master = NOTES_MASTER.to_owned();
            w.start("p:notesMasterIdLst");
            w.start("p:notesMasterId").attr("r:id", rel).end();
            w.end();
        }
        w.start("p:sldIdLst");
        for i in 0..scene.slides.len() {
            let rel = self
                .pkg
                .relate(PRESENTATION, ns::rel::SLIDE, &slide_name(i));
            w.start("p:sldId")
                .attr("id", 256 + i)
                .attr("r:id", rel)
                .end();
        }
        w.end();
        w.start("p:sldSz")
            .attr("cx", Emu::from_pt(design.size.width))
            .attr("cy", Emu::from_pt(design.size.height))
            .end();
        w.start("p:notesSz")
            .attr("cx", 6_858_000)
            .attr("cy", 9_144_000)
            .end();
        w.start("p:defaultTextStyle");
        dml::write_levels(&mut w, &vec![level_props(&design.other); 9]);
        w.end();

        if let Some(sections) = sections_xml(scene, 256) {
            w.start("p:extLst");
            w.raw(&sections);
            w.end();
        }

        for (name, kind, ct, root) in [
            (
                "/ppt/presProps.xml",
                ns::rel::PRES_PROPS,
                CT_PRES_PROPS,
                "p:presentationPr",
            ),
            (
                "/ppt/viewProps.xml",
                ns::rel::VIEW_PROPS,
                CT_VIEW_PROPS,
                "p:viewPr",
            ),
        ] {
            self.pkg.put_xml(name, ct, open_root(root).finish())?;
            self.pkg.relate(PRESENTATION, kind, name);
        }
        self.pkg
            .relate(PRESENTATION, ns::rel::THEME, "/ppt/theme/theme1.xml");
        let mut styles = XmlWriter::document();
        styles
            .start("a:tblStyleLst")
            .attr("xmlns:a", ns::A)
            .attr("def", "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}");
        self.pkg
            .put_xml("/ppt/tableStyles.xml", CT_TABLE_STYLES, styles.finish())?;
        self.pkg
            .relate(PRESENTATION, ns::rel::TABLE_STYLES, "/ppt/tableStyles.xml");
        self.pkg.put_xml(PRESENTATION, CT_PRESENTATION, w.finish())
    }
}

/// The list of sections as an extension of the presentation, if any slide
/// starts one. Every slide belongs to a section, so slides before the first
/// named one get a section of their own.
fn sections_xml(scene: &Scene, first_id: u32) -> Option<String> {
    if !scene.slides.iter().any(|s| s.section.is_some()) {
        return None;
    }
    let mut sections: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, slide) in scene.slides.iter().enumerate() {
        match (&slide.section, sections.last_mut()) {
            (Some(name), _) => sections.push((name.clone(), vec![i])),
            (None, Some(last)) => last.1.push(i),
            (None, None) => sections.push(("Start".into(), vec![i])),
        }
    }
    let mut w = XmlWriter::new();
    w.start("p:ext")
        .attr("xmlns:p", ns::P)
        .attr("uri", "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}");
    w.start("p14:sectionLst").attr("xmlns:p14", NS_P14);
    for (n, (name, slides)) in sections.iter().enumerate() {
        w.start("p14:section").attr("name", name).attr(
            "id",
            format_args!("{{6B1F3A52-0C4D-4E8A-9A77-{:012X}}}", n + 1),
        );
        w.start("p14:sldIdLst");
        for i in slides {
            w.start("p14:sldId").attr("id", first_id as usize + i).end();
        }
        w.end();
        w.end();
    }
    w.end();
    w.end();
    Some(w.finish())
}

/// A date as core properties store it. `2026-01-31` becomes midnight UTC.
fn full_date(date: &str) -> Option<String> {
    let d = date.trim();
    let full = if d.len() == 10 {
        format!("{d}T00:00:00Z")
    } else {
        d.to_owned()
    };
    kheru_ooxml::docprops::is_w3c_datetime(&full).then_some(full)
}

/// The numbers shapes get, for the lines attached to them.
fn number(shapes: &[Shape], next: &mut u32, marks: &mut Vec<(u32, u32)>) {
    for shape in shapes {
        if let Some(mark) = shape.mark {
            marks.push((mark, *next));
        }
        *next += 1;
        if let ShapeKind::Group(inner) = &shape.kind {
            number(inner, next, marks);
        }
    }
}

/// Shapes as a slide holds them, for a slide of a file that is changed:
/// drawn ones and charts. They are numbered from `first` on.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drawing(
    package: &mut Package,
    slide: &str,
    shapes: &[Shape],
    media: &[Media],
    first: u32,
    design: &Design,
    lang: Option<&str>,
    limits: &kheru_ooxml::Limits,
) -> Result<Element, Error> {
    let scene = Scene {
        newer_comments: false,
        design,
        slides: &[],
        media,
        clips: &[],
        info: &Info::default(),
        lang,
        template: None,
        plan: None,
        limits,
        deadline: None,
    };
    let mut wr = Writer {
        scene: &scene,
        pkg: std::mem::take(package),
        media_parts: vec![None; media.len()],
        clip_parts: Vec::new(),
        track_parts: std::collections::HashMap::new(),
        layout_parts: Vec::new(),
        design,
        notes_master: String::new(),
        slide_parts: Vec::new(),
        fresh: false,
        authors: Authors::default(),
        people: People::default(),
        slide_ids: Vec::new(),
        marks: Vec::new(),
        in_group: 0,
        formulas: false,
    };
    let mut w = XmlWriter::document();
    w.start("p:spTree")
        .attr("xmlns:a", ns::A)
        .attr("xmlns:r", ns::R)
        .attr("xmlns:p", ns::P);
    number(shapes, &mut first.clone(), &mut wr.marks);
    let mut next = first;
    let done = wr.shapes(&mut w, shapes, &mut next, slide);
    *package = wr.pkg;
    done?;
    w.end();
    kheru_ooxml::xml::parse(w.finish().as_bytes(), limits)
}

/// Writes the file.
///
/// `package` is the file of the template or of the presentation that is
/// changed, to be written into; without it the one of the scene's template
/// is copied.
pub fn write(scene: &Scene, package: Option<Package>) -> Result<Vec<u8>, Error> {
    if let Some(template) = scene.template {
        let package = package.unwrap_or_else(|| template.package.clone());
        return write_into(scene, template, package);
    }
    let mut wr = Writer {
        scene,
        pkg: Package::new(),
        media_parts: vec![None; scene.media.len()],
        clip_parts: vec![None; scene.clips.len()],
        track_parts: std::collections::HashMap::new(),
        layout_parts: vec![(0..scene.design.layouts.len()).map(layout_name).collect()],
        design: scene.design,
        notes_master: NOTES_MASTER.to_owned(),
        slide_parts: (0..scene.slides.len()).map(slide_name).collect(),
        fresh: true,
        authors: Authors::default(),
        people: People::default(),
        slide_ids: (0..scene.slides.len()).map(|i| 256 + i as u32).collect(),
        marks: Vec::new(),
        in_group: 0,
        formulas: false,
    };
    let has_notes = scene.slides.iter().any(|s| s.notes.is_some());
    wr.pkg.relate(ROOT, ns::rel::OFFICE_DOCUMENT, PRESENTATION);
    wr.pkg.put_xml(
        "/ppt/theme/theme1.xml",
        ns::ct::THEME,
        scene.design.theme.to_xml(),
    )?;
    wr.presentation(has_notes)?;
    wr.master()?;
    for (i, layout) in scene.design.layouts.iter().enumerate() {
        wr.layout(i, layout)?;
    }
    if has_notes {
        wr.notes_master()?;
    }
    for (i, slide) in scene.slides.iter().enumerate() {
        in_time(scene)?;
        wr.slide(i, slide, has_notes)?;
    }
    wr.comment_authors(PRESENTATION)?;

    properties(scene, &mut wr.pkg)?;
    pack(scene, &wr.pkg)
}

/// Writes the document properties, in the parts a package already has for
/// them or in new ones.
fn properties(scene: &Scene, pkg: &mut Package) -> Result<(), Error> {
    let info = scene.info;
    let date = info.date.as_deref().and_then(full_date);
    let join = |v: &[String], sep: &str| (!v.is_empty()).then(|| v.join(sep));
    let core = CoreProps {
        title: info.title.clone().or_else(|| {
            scene
                .slides
                .first()
                .map(|s| s.title.clone())
                .filter(|t| !t.is_empty())
        }),
        subject: info.subject.clone(),
        creator: join(&info.author.0, "; "),
        keywords: join(&info.keywords.0, ", "),
        language: scene.lang.map(str::to_owned),
        created: date.clone(),
        modified: date,
        ..CoreProps::default()
    };
    for (kind, default, content_type, xml) in [
        (
            ns::rel::CORE_PROPERTIES,
            "/docProps/core.xml",
            ns::ct::CORE,
            core.to_xml(),
        ),
        (
            ns::rel::EXTENDED_PROPERTIES,
            "/docProps/app.xml",
            ns::ct::APP,
            app_xml("Kheru"),
        ),
    ] {
        // Only a part that is what the relationship says is written over.
        let known = pkg.targets_by_type(ROOT, kind).into_iter().find(|name| {
            pkg.get(name)
                .is_some_and(|p| p.content_type == content_type)
        });
        match known {
            Some(name) => pkg.put_xml(&name, content_type, xml)?,
            None => {
                pkg.rels_mut(ROOT).retain(|r| r.rel_type != kind);
                pkg.put_xml(default, content_type, xml)?;
                pkg.relate(ROOT, kind, default);
            }
        }
    }
    Ok(())
}

/// The prefix a document uses for a namespace, declared on its root.
fn prefix_of(root: &Element, namespace: &str) -> Option<String> {
    root.attrs
        .iter()
        .find(|a| a.value == namespace && a.name.starts_with("xmlns:"))
        .map(|a| a.name["xmlns:".len()..].to_owned())
}

/// Removes every part nothing leads to any more.
fn sweep(pkg: &mut Package) {
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![ROOT.to_owned()];
    while let Some(source) = todo.pop() {
        let Some(rels) = pkg.rels(&source) else {
            continue;
        };
        let ids: Vec<String> = rels
            .iter()
            .filter(|r| !r.external)
            .map(|r| r.id.clone())
            .collect();
        for id in ids {
            if let Some(target) = pkg.target(&source, &id)
                && seen.insert(target.clone())
            {
                todo.push(target);
            }
        }
    }
    let lost: Vec<String> = pkg
        .names()
        .filter(|n| !seen.contains(*n))
        .map(str::to_owned)
        .collect();
    for name in lost {
        pkg.remove(&name);
    }
}

/// The identifier of a slide in the list of slides, if it is a usable one.
fn slide_id(el: &Element) -> Option<u32> {
    el.attr("id")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|id| (256..2_147_483_648).contains(id))
}

/// Makes the sections of a changed file follow its slides again: a section
/// starts where its first slide now stands, and runs to the next start.
/// The sections are put in the order of their starts, so that each holds
/// slides that stand together.
fn fix_sections(pres: &mut Element, ids: &[u32]) {
    fn section_list(pres: &mut Element) -> Option<&mut Element> {
        pres.child_mut(ns::P, "extLst")?
            .elements_mut()
            .find_map(|ext| ext.elements_mut().find(|e| e.local() == "sectionLst"))
    }
    let Some(list) = section_list(pres) else {
        return;
    };
    let place: std::collections::HashMap<u32, usize> =
        ids.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    // The sections are taken out of the list and put back in order.
    let at = list
        .children
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.local() == "section"));
    let Some(at) = at else { return };
    let mut sections: Vec<(Option<usize>, usize, Element)> = Vec::new();
    let mut rest = Vec::new();
    for node in std::mem::take(&mut list.children) {
        match node {
            Node::Element(e) if e.local() == "section" => {
                // Where it starts: at the first of its slides that is left.
                let first = e
                    .elements()
                    .filter(|l| l.local() == "sldIdLst")
                    .flat_map(|l| l.elements())
                    .filter_map(slide_id)
                    .filter_map(|id| place.get(&id).copied())
                    .min();
                sections.push((first, sections.len(), e));
            }
            other => rest.push(other),
        }
    }
    // A section without slides stays behind the one it stood behind.
    let mut key = 0usize;
    let mut keys = Vec::with_capacity(sections.len());
    for (first, _, _) in &sections {
        key = first.unwrap_or(key);
        keys.push(key);
    }
    let mut order: Vec<usize> = (0..sections.len()).collect();
    order.sort_by_key(|i| (keys[*i], *i));
    let mut sorted: Vec<(Option<usize>, Element)> = Vec::with_capacity(sections.len());
    let mut taken: Vec<Option<(Option<usize>, usize, Element)>> =
        sections.into_iter().map(Some).collect();
    for i in order {
        if let Some((first, _, e)) = taken[i].take() {
            sorted.push((first, e));
        }
    }
    // Every slide goes to the section that started last before it; slides
    // before the first start go to the first section.
    let starts: std::collections::HashMap<usize, usize> = sorted
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, (first, _))| first.map(|f| (f, i)))
        .collect();
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); sorted.len()];
    let mut current = 0;
    for (at, id) in ids.iter().enumerate() {
        if let Some(found) = starts.get(&at) {
            current = *found;
        }
        if let Some(m) = members.get_mut(current) {
            m.push(*id);
        }
    }
    let mut done = Vec::with_capacity(sorted.len());
    for ((_, mut section), ids) in sorted.into_iter().zip(members) {
        let prefix = section
            .name
            .rsplit_once(':')
            .map_or(String::new(), |(p, _)| format!("{p}:"));
        let ns_of = section.ns.clone();
        section.children.retain(|n| match n {
            Node::Element(e) => e.local() != "sldIdLst",
            Node::Text(_) => true,
        });
        let mut slides = Element::new(&format!("{prefix}sldIdLst"), &ns_of);
        for id in ids {
            let mut item = Element::new(&format!("{prefix}sldId"), &ns_of);
            item.set_attr("id", id.to_string());
            slides.children.push(Node::Element(item));
        }
        section.children.insert(0, Node::Element(slides));
        done.push(Node::Element(section));
    }
    let at = at.min(rest.len());
    rest.splice(at..at, done);
    list.children = rest;
}

/// Takes out of an element everything that uses one of the relationships.
pub(crate) fn drop_users(el: &mut Element, dead: &std::collections::HashSet<String>, depth: usize) {
    el.children.retain(|n| match n {
        Node::Element(c) => !c
            .attrs
            .iter()
            .any(|a| a.ns.as_deref() == Some(ns::R) && dead.contains(&a.value)),
        Node::Text(_) => true,
    });
    if depth < 300 {
        for child in el.elements_mut() {
            drop_users(child, dead, depth + 1);
        }
    }
}

/// Takes out of the parts that stay whatever leads to slides that are gone:
/// a button on the master that jumps to a slide, a link from one slide to
/// another, the outline of the views. Such a link would lead nowhere, or to
/// a new slide that happens to get the old name.
fn unlink_gone(
    pkg: &mut Package,
    gone: &std::collections::HashSet<String>,
    presentation: &str,
    limits: &kheru_ooxml::Limits,
) -> Result<(), Error> {
    if gone.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = pkg.names().map(str::to_owned).collect();
    for name in names {
        // The presentation's own list of slides is written anew.
        if name == presentation {
            continue;
        }
        let dead: std::collections::HashSet<String> = match pkg.rels(&name) {
            Some(rels) => rels
                .iter()
                .filter(|r| !r.external && r.rel_type == ns::rel::SLIDE)
                .filter(|r| {
                    pkg.target(&name, &r.id)
                        .is_some_and(|target| gone.contains(&target))
                })
                .map(|r| r.id.clone())
                .collect(),
            None => continue,
        };
        if dead.is_empty() {
            continue;
        }
        let kind = pkg
            .get(&name)
            .map(|p| p.content_type.clone())
            .unwrap_or_default();
        if kind.to_ascii_lowercase().ends_with("xml") {
            let mut root = pkg.xml(&name, limits)?;
            drop_users(&mut root, &dead, 0);
            pkg.put_xml(&name, &kind, root.to_document())?;
        }
        pkg.rels_mut(&name).retain(|r| !dead.contains(&r.id));
    }
    Ok(())
}

/// Whether a relationship of a template or of its presentation leads to its
/// old content or to the people who worked on it.
pub(crate) fn is_old_content(rel_type: &str) -> bool {
    [
        ns::rel::COMMENT_AUTHORS,
        "http://schemas.microsoft.com/office/2018/10/relationships/authors",
        "http://schemas.microsoft.com/office/2015/10/relationships/revisionInfo",
        "http://schemas.microsoft.com/office/2016/11/relationships/changesInfo",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
    ]
    .contains(&rel_type)
}

/// What a template says about its old content and the people who worked
/// on it, beyond its slides: it does not belong into a new presentation.
fn forget_old_content(
    pkg: &mut Package,
    presentation: &str,
    limits: &kheru_ooxml::Limits,
) -> Result<(), Error> {
    for source in [presentation, ROOT] {
        pkg.rels_mut(source)
            .retain(|r| !is_old_content(&r.rel_type));
    }
    // Which slides a show runs over: the slides are others now.
    let props = pkg
        .targets_by_type(presentation, ns::rel::PRES_PROPS)
        .into_iter()
        .find(|n| pkg.get(n).is_some_and(|p| p.content_type == CT_PRES_PROPS));
    if let Some(name) = props {
        let mut root = pkg.xml(&name, limits)?;
        let mut changed = false;
        if let Some(show) = root.child_mut(ns::P, "showPr") {
            let before = show.children.len();
            show.children.retain(|n| match n {
                Node::Element(e) => !matches!(e.local(), "sldRg" | "custShow"),
                Node::Text(_) => true,
            });
            changed = show.children.len() != before;
        }
        if changed {
            pkg.put_xml(&name, CT_PRES_PROPS, root.to_document())?;
        }
    }
    Ok(())
}

/// The part with the title and other properties of a file.
fn core_part(pkg: &Package) -> Option<String> {
    pkg.targets_by_type(ROOT, ns::rel::CORE_PROPERTIES)
        .into_iter()
        .find(|n| pkg.get(n).is_some_and(|p| p.content_type == ns::ct::CORE))
}

/// The properties of a file that `info` can change: the word for each, its
/// element and what it says.
pub(crate) fn told_properties(
    pkg: &Package,
    limits: &kheru_ooxml::Limits,
) -> Vec<(&'static str, String)> {
    let Some(root) = core_part(pkg).and_then(|n| pkg.xml(&n, limits).ok()) else {
        return Vec::new();
    };
    PROPERTIES
        .iter()
        .filter_map(|(word, space, name)| {
            let said = root.child(space, name)?.text();
            (!said.trim().is_empty()).then_some((*word, said))
        })
        .collect()
}

/// The properties `info` can change, with the namespaces and names of their
/// elements.
const PROPERTIES: [(&str, &str, &str); 3] = [
    ("title", ns::DC, "title"),
    ("subject", ns::DC, "subject"),
    ("keywords", ns::CP, "keywords"),
];

/// Writes a new title, subject or keywords into the properties of a changed
/// file. The others stay.
fn change_properties(
    info: &crate::model::Info,
    pkg: &mut Package,
    limits: &kheru_ooxml::Limits,
) -> Result<(), Error> {
    let keywords = (!info.keywords.0.is_empty()).then(|| info.keywords.0.join(", "));
    let new = [&info.title, &info.subject, &keywords];
    if new.iter().all(|v| v.is_none()) {
        return Ok(());
    }
    let (name, mut root) = match core_part(pkg) {
        Some(name) => {
            let root = pkg.xml(&name, limits)?;
            (name, root)
        }
        None => {
            let empty = CoreProps::default().to_xml();
            let name = pkg.free_name("/docProps/core", ".xml");
            pkg.rels_mut(ROOT)
                .retain(|r| r.rel_type != ns::rel::CORE_PROPERTIES);
            pkg.put_xml(&name, ns::ct::CORE, empty.clone())?;
            pkg.relate(ROOT, ns::rel::CORE_PROPERTIES, &name);
            (name, kheru_ooxml::xml::parse(empty.as_bytes(), limits)?)
        }
    };
    for ((_, space, local), value) in PROPERTIES.iter().zip(new) {
        let Some(value) = value else { continue };
        root.children
            .retain(|n| !matches!(n, Node::Element(e) if e.is(space, local)));
        if value.trim().is_empty() {
            continue;
        }
        let prefix = prefix_of(&root, space);
        let tag = format!("{}:{local}", prefix.as_deref().unwrap_or("k"));
        let mut e = Element::new(&tag, space);
        if prefix.is_none() {
            e.set_attr("xmlns:k", *space);
        }
        e.children.push(Node::Text(value.clone()));
        root.children.push(Node::Element(e));
    }
    pkg.put_xml(&name, ns::ct::CORE, root.to_document())
}

/// Takes out of the properties of a changed file what was counted and
/// listed for its old slides: their titles and how many there were.
fn forget_old_titles(pkg: &mut Package, limits: &kheru_ooxml::Limits) -> Result<(), Error> {
    let app = pkg
        .targets_by_type(ROOT, ns::rel::EXTENDED_PROPERTIES)
        .into_iter()
        .find(|n| pkg.get(n).is_some_and(|p| p.content_type == ns::ct::APP));
    let Some(name) = app else { return Ok(()) };
    let Ok(mut root) = pkg.xml(&name, limits) else {
        return Ok(());
    };
    let before = root.children.len();
    root.children.retain(|n| match n {
        Node::Element(e) => !matches!(
            e.local(),
            "TitlesOfParts"
                | "HeadingPairs"
                | "Slides"
                | "HiddenSlides"
                | "Notes"
                | "Words"
                | "Paragraphs"
                | "MMClips"
        ),
        Node::Text(_) => true,
    });
    if root.children.len() != before {
        pkg.put_xml(&name, ns::ct::APP, root.to_document())?;
    }
    Ok(())
}

/// Writes the slides into an existing file. With a template all of its
/// slides go; with a file that is changed those the plan names stay. The
/// master, the layouts, the theme and everything they use stay in both.
fn write_into(
    scene: &Scene,
    template: &crate::template::Template,
    mut pkg: Package,
) -> Result<Vec<u8>, Error> {
    use std::collections::HashSet;
    let limits = scene.limits;
    let pres_name = template.presentation.as_str();
    let mut pres = pkg.xml(pres_name, limits)?;
    let order: Vec<Slot> = match scene.plan {
        Some(plan) => plan.order.clone(),
        None => (0..scene.slides.len()).map(Slot::New).collect(),
    };
    let editing = scene.plan.is_some();
    let kept: std::collections::BTreeSet<&str> = order
        .iter()
        .filter_map(|s| match s {
            Slot::Kept(part) => Some(part.as_str()),
            Slot::New(_) => None,
        })
        .collect();

    // The slides that do not stay go, with their notes: those that are
    // notes and that no slide that stays shows as its own.
    let is_notes =
        |pkg: &Package, name: &str| pkg.get(name).is_some_and(|p| p.content_type == CT_NOTES);
    let notes_kept: HashSet<String> = kept
        .iter()
        .flat_map(|slide| pkg.targets_by_type(slide, ns::rel::NOTES_SLIDE))
        .collect();
    let mut gone: HashSet<String> = HashSet::new();
    for slide in template
        .slides
        .iter()
        .filter(|s| !kept.contains(s.as_str()))
    {
        for notes in pkg.targets_by_type(slide, ns::rel::NOTES_SLIDE) {
            if is_notes(&pkg, &notes) && !notes_kept.contains(&notes) {
                pkg.remove(&notes);
            }
        }
        pkg.remove(slide);
        gone.insert(slide.clone());
    }
    in_time(scene)?;
    // Before new slides take the names that are free now.
    unlink_gone(&mut pkg, &gone, pres_name, limits)?;
    in_time(scene)?;
    // The relationship of every slide that stays; those of the others go,
    // and so do macros.
    let mut rel_of: BTreeMap<String, String> = BTreeMap::new();
    let slide_rels: Vec<String> = pkg
        .rels(pres_name)
        .map(|r| r.by_type(ns::rel::SLIDE).map(|r| r.id.clone()).collect())
        .unwrap_or_default();
    for id in &slide_rels {
        if let Some(target) = pkg.target(pres_name, id)
            && kept.contains(target.as_str())
        {
            rel_of.entry(target).or_insert_with(|| id.clone());
        }
    }
    let kept_rels: HashSet<String> = rel_of.values().cloned().collect();
    pkg.rels_mut(pres_name).retain(|r| {
        r.rel_type != ns::rel::VBA_PROJECT
            && (r.rel_type != ns::rel::SLIDE || kept_rels.contains(&r.id))
    });
    // The preview picture shows the old content.
    pkg.rels_mut(ROOT)
        .retain(|r| r.rel_type != ns::rel::THUMBNAIL);
    if editing {
        forget_old_titles(&mut pkg, limits)?;
        change_properties(scene.info, &mut pkg, limits)?;
    } else {
        forget_old_content(&mut pkg, pres_name, limits)?;
    }

    // The identifiers the slides that stay have in the list of slides.
    let mut id_of: BTreeMap<String, u32> = BTreeMap::new();
    for item in pres
        .child(ns::P, "sldIdLst")
        .into_iter()
        .flat_map(|l| l.elements())
    {
        if let (Some(rel), Some(id)) = (item.attr_ns(ns::R, "id"), slide_id(item)) {
            id_of.entry(rel.to_owned()).or_insert(id);
        }
    }
    // Slides that stay keep their identifier, if it is one of their own;
    // the others get identifiers nothing has, within what a file may hold.
    let mut used: HashSet<u32> = HashSet::new();
    let mut own_id: BTreeMap<String, u32> = BTreeMap::new();
    for slot in &order {
        if let Slot::Kept(part) = slot
            && let Some(id) = rel_of.get(part).and_then(|rel| id_of.get(rel))
            && used.insert(*id)
        {
            own_id.insert(part.clone(), *id);
        }
    }
    let mut next_id = used.iter().max().map_or(256, |id| id + 1);
    let mut fresh_id = move |used: &mut HashSet<u32>| -> u32 {
        loop {
            if next_id >= 2_147_483_648 {
                next_id = 256;
            }
            let id = next_id;
            next_id += 1;
            if used.insert(id) {
                return id;
            }
        }
    };

    // New slides get names nothing else has. An empty part holds the name
    // until the slide is written.
    let mut slide_parts = Vec::with_capacity(order.len());
    for slot in &order {
        slide_parts.push(match slot {
            Slot::Kept(part) => part.clone(),
            Slot::New(_) => {
                let name = pkg.free_name("/ppt/slides/slide", ".xml");
                pkg.put(&name, CT_SLIDE, Vec::new())?;
                name
            }
        });
    }

    let layout_parts: Vec<Vec<String>> = scene
        .design
        .masters()
        .map(|d| {
            d.layouts
                .iter()
                .enumerate()
                .map(|(i, l)| l.part.clone().unwrap_or_else(|| layout_name(i)))
                .collect()
        })
        .collect();
    let new_notes = scene.plan.is_some_and(|p| !p.notes.is_empty());
    let has_notes = new_notes
        || order
            .iter()
            .any(|s| matches!(s, Slot::New(i) if scene.slides[*i].notes.is_some()));
    let known_master = pkg
        .targets_by_type(pres_name, ns::rel::NOTES_MASTER)
        .into_iter()
        .find(|n| {
            pkg.get(n)
                .is_some_and(|p| p.content_type == CT_NOTES_MASTER)
        });
    // The people who wrote the comments the file has. A template has
    // forgotten them by now.
    let listed = pkg
        .targets_by_type(pres_name, ns::rel::COMMENT_AUTHORS)
        .into_iter()
        .find(|n| {
            pkg.get(n)
                .is_some_and(|p| p.content_type == CT_COMMENT_AUTHORS)
        });
    let mut authors = match listed {
        Some(name) => Authors::read(&pkg.xml(&name, limits)?, &name)?,
        None => Authors::default(),
    };
    // Every comment of the file is looked at once, so that no number is
    // given twice, whatever the list says about the last one. This is
    // needed only when comments are added.
    let adds = scene.plan.is_some_and(|p| !p.comments.is_empty())
        || scene.slides.iter().any(|s| !s.comments.is_empty());
    if adds {
        let lists: Vec<String> = pkg
            .parts()
            .filter(|(_, p)| p.content_type == CT_COMMENTS)
            .map(|(name, _)| name.to_owned())
            .collect();
        for name in lists {
            in_time(scene)?;
            if let Ok(root) = pkg.xml(&name, limits) {
                authors.seen_all(&root);
            }
        }
    }
    let mut wr = Writer {
        scene,
        notes_master: known_master
            .clone()
            .unwrap_or_else(|| pkg.free_name("/ppt/notesMasters/notesMaster", ".xml")),
        pkg,
        // What a change put into the file already is not stored a second
        // time.
        media_parts: known_parts(
            scene.media.len(),
            scene.plan.map(|p| p.media.as_slice()).unwrap_or_default(),
        ),
        clip_parts: known_parts(
            scene.clips.len(),
            scene.plan.map(|p| p.clips.as_slice()).unwrap_or_default(),
        ),
        track_parts: std::collections::HashMap::new(),
        layout_parts,
        design: scene.design,
        slide_parts,
        fresh: false,
        authors,
        people: People::default(),
        slide_ids: Vec::new(),
        marks: Vec::new(),
        in_group: 0,
        formulas: false,
    };

    let p = pres
        .name
        .rsplit_once(':')
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let r = match prefix_of(&pres, ns::R) {
        Some(r) => r,
        None => {
            // A prefix the presentation does not use for something else.
            let mut r = "r".to_owned();
            while pres.attrs.iter().any(|a| a.name == format!("xmlns:{r}")) {
                r.push('r');
            }
            pres.attrs.push(Attr {
                name: format!("xmlns:{r}"),
                ns: None,
                value: ns::R.into(),
            });
            r
        }
    };
    let rel_attr = |id: String| Attr {
        name: format!("{r}:id"),
        ns: Some(Arc::from(ns::R)),
        value: id,
    };

    // With notes the presentation names one notes master, once: the one
    // it has, or a new one.
    let mut new_notes_master = None;
    if has_notes {
        if known_master.is_none() {
            wr.pkg
                .rels_mut(pres_name)
                .retain(|r| r.rel_type != ns::rel::NOTES_MASTER);
            wr.notes_master()?;
        }
        let name = wr.notes_master.clone();
        let id = wr.pkg.relate(pres_name, ns::rel::NOTES_MASTER, &name);
        let mut list = Element::new(&format!("{p}notesMasterIdLst"), ns::P);
        let mut item = Element::new(&format!("{p}notesMasterId"), ns::P);
        item.attrs.push(rel_attr(id));
        list.children.push(Node::Element(item));
        new_notes_master = Some(list);
    }

    let mut ids = Element::new(&format!("{p}sldIdLst"), ns::P);
    let mut final_ids = Vec::with_capacity(order.len());
    for (slot, part) in order.iter().zip(wr.slide_parts.clone()) {
        let (rel, id) = match slot {
            Slot::Kept(_) => {
                let rel = rel_of
                    .get(&part)
                    .cloned()
                    .ok_or_else(|| Error::Package(format!("{part} is not a slide of the file")))?;
                let id = match own_id.remove(&part) {
                    Some(id) => id,
                    None => fresh_id(&mut used),
                };
                (rel, id)
            }
            Slot::New(_) => (
                wr.pkg.relate(pres_name, ns::rel::SLIDE, &part),
                fresh_id(&mut used),
            ),
        };
        let mut item = Element::new(&format!("{p}sldId"), ns::P);
        item.set_attr("id", id.to_string());
        item.attrs.push(rel_attr(rel));
        ids.children.push(Node::Element(item));
        final_ids.push(id);
    }
    wr.slide_ids.clone_from(&final_ids);

    // The lists stand at the start of the presentation in a fixed order:
    // masters, notes masters, handout masters, slides.
    let renews_master = new_notes_master.is_some();
    pres.children.retain(|n| match n {
        Node::Element(e) => {
            !(e.is(ns::P, "sldIdLst")
                || (!editing && e.is(ns::P, "custShowLst"))
                || (renews_master && e.is(ns::P, "notesMasterIdLst")))
        }
        Node::Text(_) => true,
    });
    let place = |pres: &Element, before: &[&str]| {
        pres.children
            .iter()
            .position(|n| matches!(n, Node::Element(e) if !before.iter().any(|b| e.is(ns::P, b))))
            .unwrap_or(pres.children.len())
    };
    if let Some(list) = new_notes_master {
        let at = place(&pres, &["sldMasterIdLst"]);
        pres.children.insert(at, Node::Element(list));
    }
    let at = place(
        &pres,
        &["sldMasterIdLst", "notesMasterIdLst", "handoutMasterIdLst"],
    );
    pres.children.insert(at, Node::Element(ids));

    if editing {
        // Shows of chosen slides lose the slides that are gone.
        let gone = |e: &Element| {
            e.attr_ns(ns::R, "id")
                .is_some_and(|id| !kept_rels.contains(id))
        };
        if let Some(shows) = pres.child_mut(ns::P, "custShowLst") {
            for show in shows.elements_mut() {
                for list in show.elements_mut().filter(|e| e.local() == "sldLst") {
                    list.children.retain(|n| match n {
                        Node::Element(e) => !gone(e),
                        Node::Text(_) => true,
                    });
                }
            }
        }
        fix_sections(&mut pres, &final_ids);
    } else {
        // Sections name slides by their ids; the old ones are gone.
        if let Some(ext_list) = pres.child_mut(ns::P, "extLst") {
            ext_list.children.retain(|n| match n {
                Node::Element(e) => !e.elements().any(|c| c.local() == "sectionLst"),
                Node::Text(_) => true,
            });
        }
        if let Some(sections) = sections_xml(scene, 256) {
            let ext = kheru_ooxml::xml::parse(sections.as_bytes(), limits)?;
            if pres.child(ns::P, "extLst").is_none() {
                pres.children
                    .push(Node::Element(Element::new(&format!("{p}extLst"), ns::P)));
            }
            if let Some(list) = pres.child_mut(ns::P, "extLst") {
                list.children.push(Node::Element(ext));
            }
        }
        pres.children.retain(|n| match n {
            Node::Element(e) => !(e.is(ns::P, "extLst") && e.elements().next().is_none()),
            Node::Text(_) => true,
        });
    }

    for (at, slot) in order.iter().enumerate() {
        if let Slot::New(i) = slot {
            in_time(scene)?;
            wr.slide(at, &scene.slides[*i], has_notes)?;
        }
    }
    // New notes for slides that stay take the place of the old ones.
    // The old ones are let go of here and removed at the end, if nothing
    // else shows them.
    for (part, notes) in scene.plan.map(|p| p.notes.as_slice()).unwrap_or_default() {
        in_time(scene)?;
        wr.pkg
            .rels_mut(part)
            .retain(|r| r.rel_type != ns::rel::NOTES_SLIDE);
        let name = wr.pkg.free_name("/ppt/notesSlides/notesSlide", ".xml");
        wr.notes_slide(part, &name, notes)?;
    }
    for (part, comments) in scene
        .plan
        .map(|p| p.comments.as_slice())
        .unwrap_or_default()
    {
        in_time(scene)?;
        wr.comments(part, 0, comments)?;
    }
    wr.comment_authors(pres_name)?;
    wr.pkg
        .put_xml(pres_name, CT_PRESENTATION, pres.to_document())?;
    if !editing {
        properties(scene, &mut wr.pkg)?;
    }
    sweep(&mut wr.pkg);
    pack(scene, &wr.pkg)
}

/// The parts of `count` pictures or sounds, as far as they are in the file.
fn known_parts(count: usize, known: &[(usize, String)]) -> Vec<Option<String>> {
    let mut parts = vec![None; count];
    for (index, name) in known {
        if let Some(slot) = parts.get_mut(*index) {
            *slot = Some(name.clone());
        }
    }
    parts
}
