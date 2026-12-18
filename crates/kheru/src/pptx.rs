//! Writes a scene as a PPTX file.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::docprops::{CoreProps, app_xml};
use kheru_ooxml::drawing::{
    Effects, Fill, Geometry, Line, PictureFill, Shadow, ShapeProps, Transform,
};
use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::table as dml_table;
use kheru_ooxml::text as dml;
use kheru_ooxml::units::{Emu, angle};
use std::sync::Arc;

use kheru_ooxml::xml::{Attr, Element, Node, XmlWriter};
use kheru_ooxml::{Error, ns};

use crate::design::{Design, LayoutDef, PhDef};
use crate::model::{Info, Mask, TransitionKind, VAlign};
use crate::scene::{
    Media, Ph, PhKind, PictureShape, Rect, SceneSlide, Shape, ShapeKind, TableShape, TextShape,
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
    /// The design.
    pub design: &'a Design,
    /// The slides.
    pub slides: &'a [SceneSlide],
    /// The pictures the slides use.
    pub media: &'a [Media],
    /// Information about the presentation.
    pub info: &'a Info,
    /// The language.
    pub lang: Option<&'a str>,
    /// The file the design was read from, if any: the slides are written
    /// into it.
    pub template: Option<&'a crate::template::Template>,
    /// How large the parts of the file may get.
    pub limits: &'a kheru_ooxml::Limits,
    /// When the work has to be done, if there is a limit.
    pub deadline: Option<std::time::Instant>,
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

fn transform(frame: Rect, rotate: f64) -> Transform {
    Transform {
        rot: angle(rotate),
        ..Transform::new(
            Emu::from_pt(frame.x),
            Emu::from_pt(frame.y),
            Emu::from_pt(frame.w.max(0.0)),
            Emu::from_pt(frame.h.max(0.0)),
        )
    }
}

fn shadow() -> Effects {
    Effects {
        shadow: Some(Shadow {
            color: Color::rgb(0, 0, 0).with_alpha(0.18),
            blur: Emu::from_pt(12.0),
            distance: Emu::from_pt(3.0),
            direction: 5_400_000,
        }),
        ..Effects::default()
    }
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
    /// The part of each layout of the design.
    layout_parts: Vec<String>,
    /// The part of the notes master.
    notes_master: String,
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

    fn body(&mut self, text: &Text, part: &str) -> dml::TextBody {
        let pkg = &mut self.pkg;
        let mut link = |target: &LinkTarget, tip: Option<&str>| -> Option<dml::Hyperlink> {
            let (rel_id, action) = match target {
                LinkTarget::Url(url) => (pkg.relate_external(part, ns::rel::HYPERLINK, url), None),
                LinkTarget::Slide(n) => (
                    pkg.relate(part, ns::rel::SLIDE, &slide_name(*n)),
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
        to_body(text, &mut link)
    }

    /// The non-visual properties every shape starts with.
    fn c_nv_pr(&mut self, w: &mut XmlWriter, shape: &Shape, id: u32, part: &str) {
        w.start("p:cNvPr")
            .attr("id", id)
            .attr("name", format_args!("{} {id}", shape.name));
        if let Some(alt) = shape.alt.as_deref().filter(|a| !a.is_empty()) {
            w.attr("descr", alt);
        }
        if let Some(target) = &shape.link {
            match target {
                LinkTarget::Url(url) => {
                    let id = self.pkg.relate_external(part, ns::rel::HYPERLINK, url);
                    w.start("a:hlinkClick").attr("r:id", id).end();
                }
                LinkTarget::Slide(n) => {
                    let id = self.pkg.relate(part, ns::rel::SLIDE, &slide_name(*n));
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
        if shape.decorative && shape.alt.as_deref() == Some("") {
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

    fn text_shape(&mut self, w: &mut XmlWriter, shape: &Shape, t: &TextShape, id: u32, part: &str) {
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
        let props = if t.ph.is_some() && t.inherit_frame {
            ShapeProps {
                fill: t.fill.clone(),
                line: t.line.clone(),
                ..ShapeProps::default()
            }
        } else {
            ShapeProps {
                transform: Some(transform(shape.frame, shape.rotate)),
                geometry: Some(t.geometry.clone()),
                fill: t.fill.clone().or(t.ph.is_none().then_some(Fill::None)),
                line: t.line.clone(),
                effects: t.shadow.then(shadow),
            }
        };
        props.write(w, "p:spPr");
        let body = self.body(&t.text, part);
        body.write(w, "p:txBody");
        w.end();
    }

    fn picture(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        p: &PictureShape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        let media = self.media_part(p.media)?;
        let rel = self.pkg.relate(part, ns::rel::IMAGE, &media);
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
        w.end();
        w.end();
        PictureFill {
            rel_id: rel,
            svg_rel_id: None,
            crop: p
                .crop
                .map(|c| (c.clamp(0.0, 0.99) * 100_000.0).round() as i32),
            alpha: (p.opacity < 0.999)
                .then(|| (p.opacity.clamp(0.0, 1.0) * 100_000.0).round() as u32),
        }
        .write(w, "p:blipFill");
        let geometry = match p.mask {
            Mask::None => Geometry::rect(),
            Mask::Rounded => crate::layout::rounded(shape.frame, self.scene.design.tokens.radius),
            Mask::Circle => Geometry::Preset("ellipse", Vec::new()),
        };
        ShapeProps {
            transform: Some(transform(shape.frame, shape.rotate)),
            geometry: Some(geometry),
            fill: None,
            line: p.line.clone(),
            effects: p.shadow.then(shadow),
        }
        .write(w, "p:spPr");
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
        w.start("a:graphicFrameLocks").attr("noGrp", 1).end();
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

    fn table(&mut self, w: &mut XmlWriter, shape: &Shape, t: &TableShape, id: u32, part: &str) {
        let anchor = |a: VAlign| match a {
            VAlign::Top => "t",
            VAlign::Middle => "ctr",
            VAlign::Bottom => "b",
        };
        let rows = t
            .rows
            .iter()
            .map(|(height, cells)| dml_table::Row {
                height: Emu::from_pt(*height),
                cells: cells
                    .iter()
                    .map(|cell| {
                        let mut text = self.body(&cell.text, part);
                        text.props = dml::BodyProps::default();
                        dml_table::Cell {
                            text,
                            col_span: cell.colspan,
                            row_span: cell.rowspan,
                            merged_across: cell.merged_across,
                            merged_down: cell.merged_down,
                            margins: Some(cell.text.insets.map(Emu::from_pt)),
                            anchor: Some(anchor(cell.text.anchor)),
                            fill: cell.fill.clone(),
                            borders: cell.borders.clone(),
                        }
                    })
                    .collect(),
            })
            .collect();
        let table = dml_table::Table {
            columns: t.columns.iter().map(|c| Emu::from_pt(*c)).collect(),
            rows,
            first_row: t.header,
            ..dml_table::Table::default()
        };
        self.frame_start(w, shape, t.ph, id, part);
        w.start("a:graphic");
        w.start("a:graphicData").attr("uri", dml_table::GRAPHIC_URI);
        table.write(w);
        w.end();
        w.end();
        w.end();
    }

    fn shape(
        &mut self,
        w: &mut XmlWriter,
        shape: &Shape,
        id: u32,
        part: &str,
    ) -> Result<(), Error> {
        match &shape.kind {
            ShapeKind::Text(t) => self.text_shape(w, shape, t, id, part),
            ShapeKind::Picture(p) => self.picture(w, shape, p, id, part)?,
            ShapeKind::Table(t) => self.table(w, shape, t, id, part),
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
                flip_h,
                flip_v,
            } => {
                w.start("p:cxnSp");
                w.start("p:nvCxnSpPr");
                self.c_nv_pr(w, shape, id, part);
                w.start("p:cNvCxnSpPr").end();
                w.start("p:nvPr").end();
                w.end();
                ShapeProps {
                    transform: Some(Transform {
                        flip_h: *flip_h,
                        flip_v: *flip_v,
                        ..transform(shape.frame, shape.rotate)
                    }),
                    geometry: Some(Geometry::Preset("line", Vec::new())),
                    fill: None,
                    line: Some(line.clone()),
                    effects: None,
                }
                .write(w, "p:spPr");
                w.end();
            }
        }
        Ok(())
    }

    /// A placeholder of a master or layout, with the text that invites typing.
    fn ph_def(&mut self, w: &mut XmlWriter, def: &PhDef, id: u32, master: bool) {
        let prompt = match def.ph.kind {
            PhKind::Title | PhKind::CenterTitle => "Click to add a title",
            PhKind::SubTitle => "Click to add a subtitle",
            PhKind::Body => "Click to add text",
            PhKind::Picture => "Picture",
            PhKind::Chart => "Chart",
            PhKind::Table => "Table",
            PhKind::Date | PhKind::Footer | PhKind::SlideNumber => "",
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
            transform: Some(transform(def.frame, 0.0)),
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
                def.levels.iter().map(level_props).collect()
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
        for name in [
            "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
        ] {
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
            self.ph_def(&mut w, def, id, true);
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
        w.start("p:txStyles");
        w.start("p:titleStyle");
        dml::write_levels(&mut w, &[level_props(design.title.level(0))]);
        w.end();
        w.start("p:bodyStyle");
        dml::write_levels(
            &mut w,
            &design
                .body
                .levels
                .iter()
                .map(level_props)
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
            self.ph_def(&mut w, ph, id, false);
            id += 1;
        }
        if def.footer {
            for ph in &design.footers {
                self.ph_def(&mut w, ph, id, false);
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
        let part = slide_name(index);
        // The layout comes first, so that it is the slide's first relationship.
        self.pkg.relate(
            &part,
            ns::rel::SLIDE_LAYOUT,
            &self.layout_parts[slide.layout].clone(),
        );
        let mut w = open_root("p:sld");
        if slide.hidden {
            w.attr("show", 0);
        }
        w.start("p:cSld");
        if let Some(media) = slide.background_picture {
            let name = self.media_part(media)?;
            let rel = self.pkg.relate(&part, ns::rel::IMAGE, &name);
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
                    rel_id: rel,
                    svg_rel_id: None,
                    crop,
                    alpha: None,
                }),
            );
        } else if let Some(bg) = &slide.background {
            write_background(&mut w, bg);
        }
        tree_start(&mut w);
        for (i, shape) in slide.shapes.iter().enumerate() {
            self.shape(&mut w, shape, i as u32 + 2, &part)?;
        }
        w.end();
        w.end();
        w.start("p:clrMapOvr");
        w.start("a:masterClrMapping").end();
        w.end();
        if let Some(t) = slide.transition.filter(|t| *t != TransitionKind::None) {
            w.start("p:transition").attr("spd", "med");
            match t {
                TransitionKind::Fade => w.start("p:fade").end(),
                TransitionKind::Push => w.start("p:push").attr("dir", "l").end(),
                TransitionKind::Wipe => w.start("p:wipe").attr("dir", "r").end(),
                TransitionKind::Cut | TransitionKind::None => w.start("p:cut").end(),
            };
            w.end();
        }
        self.pkg.put_xml(&part, CT_SLIDE, w.finish())?;

        if let Some(notes) = slide.notes.as_ref().filter(|_| has_notes_master) {
            let notes_part = format!("/ppt/notesSlides/notesSlide{}.xml", index + 1);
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
            let mut body = self.body(notes, &notes_part);
            body.props = dml::BodyProps::default();
            body.write(&mut w, "p:txBody");
            w.end();
            w.end();
            w.end();
            w.start("p:clrMapOvr");
            w.start("a:masterClrMapping").end();
            w.end();
            self.pkg.relate(
                &notes_part,
                ns::rel::NOTES_MASTER,
                &self.notes_master.clone(),
            );
            self.pkg.relate(&notes_part, ns::rel::SLIDE, &part);
            self.pkg.put_xml(&notes_part, CT_NOTES, w.finish())?;
            self.pkg.relate(&part, ns::rel::NOTES_SLIDE, &notes_part);
        }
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
                transform: Some(transform(r, 0.0)),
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
        transform(Rect::new(54.0, 54.0, image_w, image_h), 0.0).write(&mut w, "a:xfrm");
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

        if let Some(sections) = sections_xml(scene) {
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
fn sections_xml(scene: &Scene) -> Option<String> {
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
            w.start("p14:sldId").attr("id", 256 + i).end();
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

/// Writes the file.
pub fn write(scene: &Scene) -> Result<Vec<u8>, Error> {
    if let Some(template) = scene.template {
        return write_into(scene, template);
    }
    let mut wr = Writer {
        scene,
        pkg: Package::new(),
        media_parts: vec![None; scene.media.len()],
        layout_parts: (0..scene.design.layouts.len()).map(layout_name).collect(),
        notes_master: NOTES_MASTER.to_owned(),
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
        match pkg.targets_by_type(ROOT, kind).into_iter().next() {
            Some(name) => pkg.put_xml(&name, content_type, xml)?,
            None => {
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

/// Writes the slides into the file the design was read from: its slides go,
/// its master, layouts, theme and everything they use stay.
fn write_into(scene: &Scene, template: &crate::template::Template) -> Result<Vec<u8>, Error> {
    let limits = kheru_ooxml::Limits::default();
    let mut pkg = template.package.clone();
    let pres_name = template.presentation.as_str();
    let mut pres = pkg.xml(pres_name, &limits)?;

    // The old slides go, with their notes.
    for slide in &template.slides {
        for notes in pkg.targets_by_type(slide, ns::rel::NOTES_SLIDE) {
            pkg.remove(&notes);
        }
        pkg.remove(slide);
    }
    // So do macros and the preview picture of the old content.
    pkg.rels_mut(pres_name)
        .retain(|r| r.rel_type != ns::rel::SLIDE && r.rel_type != ns::rel::VBA_PROJECT);
    pkg.rels_mut(ROOT)
        .retain(|r| r.rel_type != ns::rel::THUMBNAIL);

    let layout_parts: Vec<String> = scene
        .design
        .layouts
        .iter()
        .enumerate()
        .map(|(i, l)| l.part.clone().unwrap_or_else(|| layout_name(i)))
        .collect();
    let has_notes = scene.slides.iter().any(|s| s.notes.is_some());
    let known_master = pkg
        .targets_by_type(pres_name, ns::rel::NOTES_MASTER)
        .into_iter()
        .next();
    let mut wr = Writer {
        scene,
        notes_master: known_master
            .clone()
            .unwrap_or_else(|| pkg.free_name("/ppt/notesMasters/notesMaster", ".xml")),
        pkg,
        media_parts: vec![None; scene.media.len()],
        layout_parts,
    };

    let p = pres
        .name
        .rsplit_once(':')
        .map_or(String::new(), |(p, _)| format!("{p}:"));
    let r = match prefix_of(&pres, ns::R) {
        Some(r) => r,
        None => {
            pres.attrs.push(Attr {
                name: "xmlns:r".into(),
                ns: None,
                value: ns::R.into(),
            });
            "r".into()
        }
    };
    let rel_attr = |id: String| Attr {
        name: format!("{r}:id"),
        ns: Some(Arc::from(ns::R)),
        value: id,
    };

    let mut new_notes_master = None;
    if has_notes && known_master.is_none() {
        wr.notes_master()?;
        let name = wr.notes_master.clone();
        let id = wr.pkg.relate(pres_name, ns::rel::NOTES_MASTER, &name);
        let mut list = Element::new(&format!("{p}notesMasterIdLst"), ns::P);
        let mut item = Element::new(&format!("{p}notesMasterId"), ns::P);
        item.attrs.push(rel_attr(id));
        list.children.push(Node::Element(item));
        new_notes_master = Some(list);
    }

    let mut ids = Element::new(&format!("{p}sldIdLst"), ns::P);
    for i in 0..scene.slides.len() {
        let id = wr.pkg.relate(pres_name, ns::rel::SLIDE, &slide_name(i));
        let mut item = Element::new(&format!("{p}sldId"), ns::P);
        item.set_attr("id", (256 + i).to_string());
        item.attrs.push(rel_attr(id));
        ids.children.push(Node::Element(item));
    }

    // The lists stand at the start of the presentation in a fixed order:
    // masters, notes masters, handout masters, slides.
    pres.children.retain(|n| match n {
        Node::Element(e) => !(e.is(ns::P, "sldIdLst") || e.is(ns::P, "custShowLst")),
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

    // Sections name slides by their ids; the old ones are gone.
    if let Some(ext_list) = pres.child_mut(ns::P, "extLst") {
        ext_list.children.retain(|n| match n {
            Node::Element(e) => !e.elements().any(|c| c.local() == "sectionLst"),
            Node::Text(_) => true,
        });
    }
    if let Some(sections) = sections_xml(scene) {
        let ext = kheru_ooxml::xml::parse(sections.as_bytes(), &limits)?;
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

    for (i, slide) in scene.slides.iter().enumerate() {
        in_time(scene)?;
        wr.slide(i, slide, has_notes)?;
    }
    wr.pkg
        .put_xml(pres_name, CT_PRESENTATION, pres.to_document())?;
    properties(scene, &mut wr.pkg)?;
    sweep(&mut wr.pkg);
    pack(scene, &wr.pkg)
}
