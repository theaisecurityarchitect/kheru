//! Presentations written into a template: a file whose master, layouts,
//! colours and fonts are kept, and whose slides are replaced.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::{Package, ROOT};
use serde_json::{Value, json};

/// Long enough to draw a layout.
const TIME: std::time::Duration = std::time::Duration::from_secs(60);

/// A template to test with: a presentation Kheru wrote itself, with notes,
/// sections, a chart and a picture, so that there is something to clear out.
fn template() -> Vec<u8> {
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        kheru_ooxml::image::solid_png(4, 3, [200, 30, 30, 255]),
    );
    let json = r#"{"kheru": 1, "theme": "forest", "slides": [
        {"title": "Old title", "subtitle": "Old subtitle", "notes": "Old notes", "section": "Old section"},
        {"title": "Old chart", "chart": {"kind": "line", "series": [{"name": "s", "values": [1, 2]}]}},
        {"title": "Old picture", "content": {"type": "picture", "src": "logo.png", "alt": ""}}
    ]}"#;
    render(json.as_bytes(), &assets, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn with(template: Vec<u8>) -> Assets {
    let mut assets = Assets::new();
    assets.insert("company.pptx".into(), template);
    assets
}

const DECK: &str = r#"{"kheru": 1, "template": "company.pptx", "info": {"title": "New"},
    "footer": {"text": "Confidential"}, "slides": [
    {"title": "New title", "subtitle": "New subtitle", "notes": "New notes"},
    {"title": "Points", "section": "Part one", "bullets": ["One", "Two"]},
    {"title": "Figures", "chart": {"kind": "column", "series": [{"name": "s", "values": [3, 4]}]}},
    {"title": "Sides", "layout": "two_columns", "left": ["Left"], "right": ["Right"]}
]}"#;

fn count(pkg: &Package, prefix: &str) -> usize {
    pkg.names().filter(|n| n.starts_with(prefix)).count()
}

#[test]
fn slides_are_replaced_and_the_design_is_kept() {
    let template = template();
    let before = sound(&template);
    let out = render(DECK.as_bytes(), &with(template.clone()), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    assert_eq!(out.slides, 4);
    let after = sound(&out.pptx);

    // Four new slides; nothing of the old ones is left, not their notes,
    // their chart or their picture.
    assert_eq!(count(&after, "/ppt/slides/slide"), 4);
    assert_eq!(count(&after, "/ppt/notesSlides/"), 1);
    assert_eq!(count(&after, "/ppt/charts/chart"), 1);
    assert_eq!(count(&after, "/ppt/media/"), 0);
    let all: String = after
        .names()
        .filter(|n| n.ends_with(".xml"))
        .map(|n| text(&after, n))
        .collect();
    assert!(!all.contains("Old "), "old content is left");
    assert!(all.contains("New title") && all.contains("New notes") && all.contains("Part one"));
    assert!(!all.contains("Old section"));

    // Master, layouts and theme are the template's, byte for byte.
    for name in before.names().filter(|n| {
        n.starts_with("/ppt/slideMasters/")
            || n.starts_with("/ppt/slideLayouts/")
            || *n == "/ppt/theme/theme1.xml"
    }) {
        assert_eq!(before.get(name), after.get(name), "{name}");
    }
    // Every slide uses a layout of the template.
    for i in 1..=4 {
        let slide = format!("/ppt/slides/slide{i}.xml");
        let layouts = after.targets_by_type(&slide, ns::rel::SLIDE_LAYOUT);
        assert_eq!(layouts.len(), 1);
        assert!(before.contains(&layouts[0]), "{layouts:?}");
    }
    // The presentation lists exactly the new slides.
    let pres = text(&after, "/ppt/presentation.xml");
    assert_eq!(pres.matches("<p:sldId ").count(), 4);
    assert_eq!(pres.matches("<p:sldMasterId ").count(), 1);
    // The title is the new one.
    let core = after.targets_by_type(ROOT, ns::rel::CORE_PROPERTIES);
    assert!(text(&after, &core[0]).contains("<dc:title>New</dc:title>"));

    // The same input gives the same file.
    let again = render(DECK.as_bytes(), &with(template), &Limits::default()).unwrap();
    assert_eq!(out.pptx, again.pptx);
}

#[test]
fn a_result_can_be_a_template_again() {
    let first = render(DECK.as_bytes(), &with(template()), &Limits::default()).unwrap();
    let second = render(
        DECK.as_bytes(),
        &with(first.pptx.clone()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let (a, b) = (sound(&first.pptx), sound(&second.pptx));
    assert_eq!(a.len(), b.len());
    assert_eq!(count(&b, "/ppt/slides/slide"), 4);
}

#[test]
fn a_template_file_becomes_a_presentation() {
    // A .potx differs from a .pptx in the type of its main part.
    let mut pkg = sound(&template());
    let potx = "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml";
    pkg.get_mut("/ppt/presentation.xml").unwrap().content_type = potx.into();
    let out = render(
        DECK.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let after = sound(&out.pptx);
    assert_eq!(
        after.get("/ppt/presentation.xml").unwrap().content_type,
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"
    );
}

#[test]
fn layouts_can_be_chosen_by_name() {
    let template = template();
    let pkg = sound(&template);
    // The name of some layout of the template.
    let layout = text(&pkg, "/ppt/slideLayouts/slideLayout2.xml");
    let name = layout
        .split("<p:cSld name=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let json = format!(
        r#"{{"kheru": 1, "template": "company.pptx", "slides": [{{"title": "x", "layout_name": "{}"}}]}}"#,
        name.to_uppercase()
    );
    let out = render(json.as_bytes(), &with(template.clone()), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let after = sound(&out.pptx);
    assert_eq!(
        after.targets_by_type("/ppt/slides/slide1.xml", ns::rel::SLIDE_LAYOUT),
        ["/ppt/slideLayouts/slideLayout2.xml"]
    );

    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "x", "layout_name": "No such layout"}]}"#;
    let err = render(json.as_bytes(), &with(template), &Limits::default()).unwrap_err();
    assert_eq!(err.problems[0].path, "/slides/0/layout_name");
    assert!(
        err.problems[0].hint.as_deref().unwrap_or("").contains(name),
        "{err}"
    );
}

#[test]
fn what_a_template_overrides_is_said() {
    let json = r#"{"kheru": 1, "template": "company.pptx", "theme": "midnight", "size": "4:3",
        "slides": [{"title": "x"}]}"#;
    let out = render(json.as_bytes(), &with(template()), &Limits::default()).unwrap();
    let paths: Vec<&str> = out.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(paths, ["/theme", "/size"]);
}

#[test]
fn a_template_that_is_missing_or_broken_is_an_error() {
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "x"}]}"#;
    let limits = Limits::default();
    let err = render(json.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert_eq!(err.problems[0].path, "/template");
    assert!(err.problems[0].message.contains("company.pptx"));

    for junk in [&b"not a file"[..], b"PK\x03\x04 and then nothing", b""] {
        let err = render(json.as_bytes(), &with(junk.to_vec()), &limits).unwrap_err();
        assert_eq!(err.problems[0].path, "/template", "{err}");
    }

    // A package that is no presentation: a chart's workbook.
    let out = render(
        br#"{"kheru": 1, "slides": [{"title": "x", "chart": {"kind": "line", "series": [{"name": "s", "values": [1]}]}}]}"#,
        &Assets::new(),
        &limits,
    )
    .unwrap();
    let pkg = sound(&out.pptx);
    let workbook = pkg.names().find(|n| n.ends_with(".xlsx")).unwrap();
    let err = render(
        json.as_bytes(),
        &with(pkg.get(workbook).unwrap().data.clone()),
        &limits,
    )
    .unwrap_err();
    assert_eq!(err.problems[0].path, "/template", "{err}");

    // Damage anywhere in a real template gives an error or a file, never a crash.
    let good = template();
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    for _ in 0..300 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let mut bad = good.clone();
        let at = (state as usize) % bad.len();
        bad[at] ^= 1u8 << (state >> 61);
        if let Ok(out) = render(json.as_bytes(), &with(bad), &limits) {
            sound(&out.pptx);
        }
    }
    // The archive checks its content, so damage is also done inside the
    // parts: bytes changed, cut off, or one piece of markup put for another.
    let pkg = sound(&good);
    let names: Vec<String> = pkg
        .names()
        .filter(|n| n.ends_with(".xml") || n.ends_with(".rels"))
        .map(str::to_owned)
        .collect();
    let swaps = [
        ("<p:sp>", "<p:pic>"),
        ("type=\"title\"", "type=\"nonsense\""),
        ("idx=\"1\"", "idx=\"4294967295\""),
        ("cx=\"", "cx=\"-9"),
        ("sz=\"", "sz=\"99999999"),
        ("<a:off ", "<a:ext "),
        ("r:id=\"rId1\"", "r:id=\"rId999\""),
        ("<p:sldLayoutIdLst>", "<p:sldLayoutIdLst><p:sldLayoutId/>"),
        ("lvl1pPr", "lvl9pPr"),
        ("val=\"", "val=\"x"),
    ];
    let mut rendered = 0;
    for round in 0..240 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let mut bad = pkg.clone();
        let name = &names[(state as usize) % names.len()];
        let data = &mut bad.get_mut(name).unwrap().data;
        match round % 3 {
            0 => {
                let at = (state >> 8) as usize % data.len();
                data[at] = b"<>\"/ a0"[(state >> 40) as usize % 7];
            }
            1 => data.truncate((state >> 8) as usize % data.len()),
            _ => {
                let (from, to) = swaps[(state >> 8) as usize % swaps.len()];
                *data = String::from_utf8_lossy(data)
                    .replacen(from, to, 1)
                    .into_bytes();
            }
        }
        if let Ok(out) = render(DECK.as_bytes(), &with(bad.write().unwrap()), &limits) {
            sound(&out.pptx);
            rendered += 1;
        }
    }
    // Some damage is harmless; most of it must be noticed.
    assert!(rendered > 0 && rendered < 240, "{rendered}");
}

#[test]
fn a_template_must_not_reach_outside_itself() {
    // A picture linked from elsewhere would be fetched when the file opens.
    let mut pkg = sound(&template());
    pkg.relate_external(
        "/ppt/slideMasters/slideMaster1.xml",
        ns::rel::IMAGE,
        "https://example.com/track.png",
    );
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "x"}]}"#;
    let err = render(
        json.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(err.problems[0].path, "/template");
    assert!(err.problems[0].message.contains("outside itself"), "{err}");
}

#[test]
fn macros_of_a_template_are_not_carried_over() {
    let mut pkg = sound(&template());
    pkg.put(
        "/ppt/vbaProject.bin",
        "application/vnd.ms-office.vbaProject",
        vec![1, 2, 3],
    )
    .unwrap();
    pkg.relate(
        "/ppt/presentation.xml",
        ns::rel::VBA_PROJECT,
        "/ppt/vbaProject.bin",
    );
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "x"}]}"#;
    let out = render(
        json.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let after = sound(&out.pptx);
    assert!(!after.contains("/ppt/vbaProject.bin"));
}

/// Two presentations of Kheru in one file: the slide master of the second
/// stands behind that of the first.
fn two_masters() -> Vec<u8> {
    let one = |theme: &str| {
        let json = format!(
            r#"{{"kheru": 1, "theme": "{theme}", "slides": [{{"title": "Old {theme}"}}]}}"#
        );
        let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
        Package::read(&out.pptx, &kheru_ooxml::Limits::default()).unwrap()
    };
    let (mut first, second) = (one("forest"), one("midnight"));
    let moved = |name: &str| {
        let dot = name.rfind('.').unwrap();
        format!("{}_b{}", &name[..dot], &name[dot..])
    };
    let theirs: Vec<&str> = second
        .names()
        .filter(|n| {
            n.starts_with("/ppt/slideMasters/")
                || n.starts_with("/ppt/slideLayouts/")
                || *n == "/ppt/theme/theme1.xml"
        })
        .collect();
    for name in &theirs {
        let kind = &second.get(name).unwrap().content_type;
        let mut xml = text(&second, name);
        // The numbers of masters and layouts are counted through.
        for id in 2_147_483_648_u64..2_147_483_700 {
            xml = xml.replace(&format!("id=\"{id}\""), &format!("id=\"{}\"", id + 1000));
        }
        first.put_xml(&moved(name), kind, xml).unwrap();
        for rel in second.rels(name).into_iter().flat_map(|r| r.iter()) {
            let target = moved(&second.target(name, &rel.id).unwrap());
            let id = first.relate(&moved(name), &rel.rel_type, &target);
            assert_eq!(id, rel.id);
        }
    }
    let pres = "/ppt/presentation.xml";
    let id = first.relate(
        pres,
        ns::rel::SLIDE_MASTER,
        "/ppt/slideMasters/slideMaster1_b.xml",
    );
    let kind = first.get(pres).unwrap().content_type.clone();
    let xml = text(&first, pres).replace(
        "</p:sldMasterIdLst>",
        &format!("<p:sldMasterId id=\"2147484900\" r:id=\"{id}\"/></p:sldMasterIdLst>"),
    );
    first.put_xml(pres, &kind, xml).unwrap();
    first.write().unwrap()
}

#[test]
fn every_master_of_a_template_can_be_used() {
    let file = two_masters();
    let masters = |json: &str| -> Vec<bool> {
        let out = render(json.as_bytes(), &with(file.clone()), &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
        let pkg = sound(&out.pptx);
        assert_eq!(count(&pkg, "/ppt/slideMasters/"), 2);
        // Whether a slide uses a layout of the second master.
        (1..=out.slides)
            .map(|i| {
                let slide = format!("/ppt/slides/slide{i}.xml");
                pkg.targets_by_type(&slide, ns::rel::SLIDE_LAYOUT)[0].contains("_b.")
            })
            .collect()
    };
    let names: Vec<String> = {
        let pkg = Package::read(&file, &kheru_ooxml::Limits::default()).unwrap();
        ["theme1", "theme1_b"]
            .map(|t| {
                let xml = text(&pkg, &format!("/ppt/theme/{t}.xml"));
                let at = xml.find(" name=\"").unwrap() + 7;
                xml[at..].split('"').next().unwrap().to_owned()
            })
            .into()
    };
    assert_ne!(names[0], names[1]);
    let json = format!(
        r#"{{"kheru": 1, "template": "company.pptx", "slides": [
            {{"title": "a"}}, {{"title": "b", "master": "{}"}}, {{"title": "c", "master": "2", "bullets": ["x"]}},
            {{"title": "d"}}]}}"#,
        names[1]
    );
    assert_eq!(masters(&json), [false, true, true, false]);
    let json = r#"{"kheru": 1, "template": "company.pptx", "master": "2", "slides": [
        {"title": "a"}, {"title": "b", "master": "1"}]}"#;
    assert_eq!(masters(json), [true, false]);
    let json =
        r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "a", "master": "Nope"}]}"#;
    let failure = render(json.as_bytes(), &with(file.clone()), &Limits::default()).unwrap_err();
    assert_eq!(failure.problems[0].path, "/slides/0/master");
    assert!(
        failure.problems[0]
            .hint
            .as_deref()
            .is_some_and(|h| h.contains(&names[1])),
        "{failure}"
    );
    if let Ok(dir) = std::env::var("KHERU_KEEP") {
        std::fs::write(format!("{dir}/two.pptx"), file).unwrap();
    }
}

#[test]
fn a_master_that_cannot_be_used_matters_only_to_who_names_it() {
    let mut pkg = Package::read(&two_masters(), &kheru_ooxml::Limits::default()).unwrap();
    let name = "/ppt/slideMasters/slideMaster1_b.xml";
    let kind = pkg.get(name).unwrap().content_type.clone();
    let xml = text(&pkg, name);
    let (a, b) = (
        xml.find("<p:sldLayoutIdLst>").unwrap(),
        xml.find("</p:sldLayoutIdLst>").unwrap() + "</p:sldLayoutIdLst>".len(),
    );
    pkg.put_xml(name, &kind, format!("{}{}", &xml[..a], &xml[b..]))
        .unwrap();
    let file = pkg.write().unwrap();
    for json in [
        r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "a"}]}"#,
        r#"{"kheru": 1, "edit": "company.pptx", "changes": [{"slide": 1, "title": "New"}]}"#,
    ] {
        render(json.as_bytes(), &with(file.clone()), &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
    }
    let json =
        r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "a", "master": "2"}]}"#;
    let failure = render(json.as_bytes(), &with(file), &Limits::default()).unwrap_err();
    let message = &failure.problems[0].message;
    assert!(
        message.contains("cannot be used") && message.contains("layouts"),
        "{message}"
    );
}

#[test]
fn a_list_of_masters_names_masters() {
    let mut pkg = Package::read(&two_masters(), &kheru_ooxml::Limits::default()).unwrap();
    let pres = "/ppt/presentation.xml";
    let kind = pkg.get(pres).unwrap().content_type.clone();
    let slide = pkg.targets_by_type(pres, ns::rel::SLIDE)[0].clone();
    let id = pkg.relate(pres, ns::rel::SLIDE_MASTER, &slide);
    let xml = text(&pkg, pres).replace(
        "</p:sldMasterIdLst>",
        &format!("<p:sldMasterId id=\"2147490000\" r:id=\"{id}\"/></p:sldMasterIdLst>"),
    );
    pkg.put_xml(pres, &kind, xml).unwrap();
    let file = pkg.write().unwrap();
    for json in [
        r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "a"}]}"#,
        r#"{"kheru": 1, "edit": "company.pptx", "changes": [{"slide": 1, "title": "New"}]}"#,
    ] {
        let failure = render(json.as_bytes(), &with(file.clone()), &Limits::default()).unwrap_err();
        let message = &failure.problems[0].message;
        assert!(message.contains("not a master"), "{message}");
    }
}

/// The template with more on its slide master: `shapes` behind its
/// placeholders, where `LOGO` stands for a picture that is grey in one half
/// and white in the other.
fn decorated(shapes: &str) -> Package {
    let mut pkg = Package::read(&template(), &kheru_ooxml::Limits::default()).unwrap();
    let logo = "/ppt/media/decor.png";
    pkg.put(
        logo,
        "image/png",
        kheru_ooxml::image::solid_png(30, 20, [100, 100, 100, 255]),
    )
    .unwrap();
    let master = "/ppt/slideMasters/slideMaster1.xml";
    let id = pkg.relate(master, ns::rel::IMAGE, logo);
    change(&mut pkg, master, |xml| {
        let at = xml.find("<p:sp>").unwrap();
        let shapes = shapes.replace("LOGO", &id);
        format!("{}{shapes}{}", &xml[..at], &xml[at..])
    });
    pkg
}

fn change(pkg: &mut Package, name: &str, by: impl Fn(String) -> String) {
    let kind = pkg.get(name).unwrap().content_type.clone();
    let xml = by(text(pkg, name));
    pkg.put_xml(name, &kind, xml).unwrap();
}

/// A place in points.
fn at(x: i64, y: i64, w: i64, h: i64) -> String {
    let [x, y, w, h] = [x, y, w, h].map(|v| v * 12_700);
    format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
}

fn block(name: &str, place: &str, fill: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="900" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{place}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr></p:sp>"#
    )
}

fn picture(name: &str, place: &str, changes: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="901" name="{name}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="LOGO">{changes}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{place}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

const BLACK: &str = r#"<a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#;

fn found(pkg: &Package, elements: &str) -> Vec<(String, String)> {
    let json = format!(
        r#"{{"kheru": 1, "template": "company.pptx", "slides": [
            {{"title": "T", "bullets": ["One"], "elements": [{elements}]}}]}}"#
    );
    let out = render(
        json.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    out.warnings
        .into_iter()
        .map(|w| (w.path, w.message))
        .collect()
}

#[test]
fn text_is_checked_against_the_decoration_of_a_template() {
    let pkg = decorated(&block("Band", &at(0, 300, 480, 100), BLACK));
    let text = |x: i64, y: i64, more: &str| {
        format!(
            r##"{{"type": "text", "content": "Some words", "x": {x}, "y": {y}, "width": 300, "height": 40{more}}}"##
        )
    };
    let dark = r##", "color": "#000000""##;
    let over = found(&pkg, &text(100, 330, dark));
    assert!(
        over.iter()
            .any(|(p, m)| p == "/slides/0/elements/0" && m.contains("contrast of 1.0")),
        "{over:?}"
    );
    // Beside the band it can be read, and on the band in white; a frame that
    // only reaches over it with its empty part is fine.
    for fine in [
        text(500, 330, dark),
        text(100, 330, r##", "color": "#FFFFFF""##),
        text(100, 330, r##", "color": "#000000", "fill": "#FFFFFF""##),
        text(100, 265, dark).replace("\"height\": 40", "\"height\": 100"),
    ] {
        assert_eq!(found(&pkg, &fine), [], "{fine}");
    }
}

#[test]
fn a_logo_of_a_template_is_not_covered_without_a_word() {
    let pkg = decorated(&picture("Company logo", &at(800, 420, 90, 60), ""));
    let box_at = |x: i64| {
        format!(
            r##"{{"type": "shape", "shape": "rectangle", "x": {x}, "y": 430, "width": 100, "height": 60, "fill": "#334455", "content": "Box", "color": "#FFFFFF"}}"##
        )
    };
    let over = found(&pkg, &box_at(780));
    assert!(
        over.iter()
            .any(|(p, m)| p == "/slides/0/elements/0"
                && m.contains("\"Company logo\" of the template")),
        "{over:?}"
    );
    assert_eq!(found(&pkg, &box_at(600)), []);
    // A picture over the whole slide is a background, not a logo.
    let pkg = decorated(&picture("Paper", &at(0, 0, 960, 540), ""));
    assert!(
        !found(&pkg, &box_at(780))
            .iter()
            .any(|(_, m)| m.contains("on top of")),
    );
}

#[test]
fn layouts_that_turn_the_colours_around_are_understood() {
    let mut pkg = decorated("");
    // Every layout is light on dark, whatever the master says.
    let layouts: Vec<String> = pkg
        .names()
        .filter(|n| n.starts_with("/ppt/slideLayouts/slideLayout"))
        .map(str::to_owned)
        .collect();
    let turned = r#"<p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>"#;
    for name in &layouts {
        change(&mut pkg, name, |xml| {
            xml.replace("<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>", turned)
        });
        assert!(text(&pkg, name).contains("overrideClrMapping"));
    }
    let words = |color: &str| {
        format!(
            r##"{{"type": "text", "content": "Some words", "x": 500, "y": 400, "width": 300, "height": 40{color}}}"##
        )
    };
    let usual = found(&pkg, &words(""));
    assert!(
        !usual.iter().any(|(p, _)| p == "/slides/0/elements/0"),
        "{usual:?}"
    );
    let black = found(&pkg, &words(r##", "color": "#000000""##));
    assert!(
        black
            .iter()
            .any(|(p, m)| p == "/slides/0/elements/0" && m.contains("contrast")),
        "{black:?}"
    );
}

#[test]
fn pictures_of_a_template_show_their_changed_colours() {
    let two = r#"<a:duotone><a:srgbClr val="000000"/><a:srgbClr val="FF0000"/></a:duotone>"#;
    let light = r#"<a:lum bright="70000" contrast="-70000"/>"#;
    let shapes = [
        picture("Two", &at(0, 0, 100, 100), two),
        picture("Light", &at(100, 0, 100, 100), light),
        picture("Grey", &at(200, 0, 100, 100), "<a:grayscl/>"),
        picture("Black", &at(300, 0, 100, 100), r#"<a:biLevel thresh="50000"/>"#),
        block(
            "Window",
            &at(400, 0, 100, 100),
            BLACK,
        )
        .replace("<p:sp>", r#"<p:sp useBgFill="1">"#),
        picture("Lost", &at(500, 0, 100, 100), "").replace("LOGO", "rId999"),
        // Tiles of 22.5 by 15 points, every second one mirrored.
        block(
            "Tiles",
            &at(600, 0, 100, 100),
            r#"<a:blipFill><a:blip r:embed="LOGO"/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="xy" algn="ctr"/></a:blipFill>"#,
        ),
    ]
    .concat();
    let mut pkg = decorated(&shapes);
    // A background of the theme is a picture that the theme names.
    let theme = "/ppt/theme/theme1.xml";
    let id = pkg.relate(theme, ns::rel::IMAGE, "/ppt/media/decor.png");
    change(&mut pkg, theme, |xml| {
        let at = xml.find("<a:bgFillStyleLst>").unwrap() + "<a:bgFillStyleLst>".len();
        format!(
            r#"{}<a:blipFill><a:blip xmlns:r="{}" r:embed="{id}"><a:duotone><a:srgbClr val="0000FF"/><a:schemeClr val="phClr"/></a:duotone></a:blip><a:stretch/></a:blipFill>{}"#,
            &xml[..at],
            ns::R,
            &xml[at..]
        )
    });
    let master = "/ppt/slideMasters/slideMaster1.xml";
    change(&mut pkg, master, |xml| {
        let (a, b) = (
            xml.find("<p:bg>").unwrap(),
            xml.find("</p:bg>").unwrap() + "</p:bg>".len(),
        );
        format!(
            r#"{}<p:bg><p:bgRef idx="1001"><a:srgbClr val="FFFFFF"/></p:bgRef></p:bg>{}"#,
            &xml[..a],
            &xml[b..]
        )
    });
    let limits = kheru_view::Limits::default();
    let layouts = kheru_view::Layouts::new(&pkg, &limits).unwrap();
    let part = pkg
        .targets_by_type(master, ns::rel::SLIDE_LAYOUT)
        .into_iter()
        .find(|p| text(&pkg, p).contains(r#"type="titleOnly""#))
        .unwrap();
    let behind = layouts.behind(&part, None, None, 480, TIME).unwrap();
    // Grey 100 is as bright as 0.392 of white.
    assert_eq!(behind.at(50.0, 50.0), Some([100, 0, 0]));
    let lighter = behind.at(150.0, 50.0).unwrap()[0];
    assert!((214..=222).contains(&lighter), "{lighter}");
    assert_eq!(behind.at(250.0, 50.0), Some([100; 3]));
    assert_eq!(behind.at(350.0, 50.0), Some([0; 3]));
    let ground = behind.at(800.0, 200.0);
    assert_eq!(ground, Some([100, 100, 255]));
    assert_eq!(behind.at(450.0, 50.0), ground);
    assert_eq!(behind.at(650.0, 50.0), Some([100; 3]));
    // What cannot be drawn has no colour that could be known.
    assert_eq!(behind.at(550.0, 50.0), None);
    assert_eq!(behind.at(-1.0, 50.0), None);
    // Another colour behind it all.
    let green = layouts
        .behind(&part, Some([0, 200, 0]), None, 480, TIME)
        .unwrap();
    assert_eq!(green.at(800.0, 200.0), Some([0, 200, 0]));
    assert_eq!(green.at(450.0, 50.0), Some([0, 200, 0]));
}

#[test]
fn content_keeps_clear_of_a_title_at_the_bottom() {
    let mut pkg = decorated("");
    let layouts: Vec<String> = pkg
        .names()
        .filter(|n| n.starts_with("/ppt/slideLayouts/slideLayout"))
        .map(str::to_owned)
        .collect();
    for name in &layouts {
        change(&mut pkg, name, |xml| {
            if !xml.contains(r#"type="titleOnly""#) {
                return xml;
            }
            let title = xml.find(r#"<p:ph type="title""#).unwrap();
            let tail = &xml[title..];
            let props = title + tail.find("<p:spPr").unwrap();
            let end = props + xml[props..].find('>').unwrap() + 1;
            let empty = xml[..end].ends_with("/>");
            let place = at(60, 440, 800, 60);
            if empty {
                format!("{}<p:spPr>{place}</p:spPr>{}", &xml[..props], &xml[end..])
            } else {
                let close = end + xml[end..].find("</p:spPr>").unwrap();
                format!("{}{place}{}", &xml[..end], &xml[close..])
            }
        });
    }
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [
        {"title": "Below", "chart": {"kind": "column", "series": [{"name": "s", "values": [3, 4]}]}}]}"#;
    let out = render(
        json.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
}

#[test]
fn a_design_saved_by_itself_is_a_template() {
    // As PowerPoint saves it: the main part is the manager of the theme,
    // and the presentation lies beside it, with variants of the design.
    let mut pkg = Package::read(&template(), &kheru_ooxml::Limits::default()).unwrap();
    let kind = "application/vnd.openxmlformats-officedocument.themeManager+xml";
    let manager = "/ppt/theme/themeManager.xml";
    pkg.put_xml(
        manager,
        kind,
        format!(r#"<a:themeManager xmlns:a="{}"/>"#, ns::A),
    )
    .unwrap();
    pkg.put_xml(
        "/themeVariants/themeVariantManager.xml",
        "application/vnd.ms-office.themeVariantManager+xml",
        "<v/>".into(),
    )
    .unwrap();
    pkg.rels_mut(ROOT).retain(|_| false);
    pkg.relate(ROOT, ns::rel::OFFICE_DOCUMENT, manager);
    pkg.relate(
        ROOT,
        "http://schemas.microsoft.com/office/2011/relationships/themeVariants",
        "/themeVariants/themeVariantManager.xml",
    );
    let design = pkg.write().unwrap();
    let out = render(DECK.as_bytes(), &with(design), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let after = sound(&out.pptx);
    assert_eq!(count(&after, "/ppt/slides/slide"), 4);
    assert!(
        !after
            .names()
            .any(|n| n.contains("ariant") || n.contains("anager"))
    );

    // Without a presentation it is of no use, and that is said.
    pkg.remove("/ppt/presentation.xml");
    let failure = render(
        DECK.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(
        failure.problems[0]
            .message
            .contains("not a PowerPoint file")
    );
}

#[test]
fn what_is_drawn_of_a_layout_has_limits() {
    let pkg = decorated("");
    let limits = kheru_view::Limits::default();
    let part = pkg
        .targets_by_type("/ppt/slideMasters/slideMaster1.xml", ns::rel::SLIDE_LAYOUT)
        .remove(0);
    let layouts = kheru_view::Layouts::new(&pkg, &limits).unwrap();
    // Without time nothing is drawn; that does not end the time of others.
    assert!(
        layouts
            .behind(&part, None, None, 480, std::time::Duration::ZERO)
            .is_err()
    );
    assert!(
        layouts
            .behind(&part, None, None, 480, TIME)
            .unwrap()
            .bytes()
            >= 480 * 270 * 4
    );
    // A slide of 1 by 56 inches is drawn narrow, not endlessly high.
    let mut tall = pkg;
    change(&mut tall, "/ppt/presentation.xml", |xml| {
        let a = xml.find("<p:sldSz").unwrap();
        let b = a + xml[a..].find("/>").unwrap();
        format!(
            r#"{}<p:sldSz cx="914400" cy="51206400"{}"#,
            &xml[..a],
            &xml[b..]
        )
    });
    let layouts = kheru_view::Layouts::new(&tall, &limits).unwrap();
    assert!(
        layouts
            .behind(&part, None, None, 480, TIME)
            .unwrap()
            .bytes()
            < 480 * 1000 * 4
    );
}

#[test]
fn every_layout_may_use_the_colours_in_its_own_way() {
    // More ways than one master usually has; the last one writes its titles
    // in the colour of its background.
    let mut pkg = Package::read(&template(), &kheru_ooxml::Limits::default()).unwrap();
    let names: Vec<String> =
        pkg.targets_by_type("/ppt/slideMasters/slideMaster1.xml", ns::rel::SLIDE_LAYOUT);
    let accents = [
        "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    ];
    let mut others = accents.iter();
    for name in &names {
        let title_only = text(&pkg, name).contains(r#"type="titleOnly""#);
        let ink = if title_only {
            "lt1"
        } else {
            others.next().unwrap_or(&"dk2")
        };
        change(&mut pkg, name, |xml| {
            let a = xml.find("<p:clrMapOvr>").unwrap();
            let b = xml.find("</p:clrMapOvr>").unwrap();
            format!(
                r#"{}<p:clrMapOvr><a:overrideClrMapping bg1="lt1" tx1="{ink}" bg2="lt2" tx2="{ink}" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>{}"#,
                &xml[..a],
                &xml[b..]
            )
        });
    }
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [
        {"layout": "title_only", "title": "Nobody can read this"}]}"#;
    let out = render(
        json.as_bytes(),
        &with(pkg.write().unwrap()),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert!(
        out.warnings
            .iter()
            .any(|w| w.path == "/slides/0/title" && w.message.contains("contrast of 1.0")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn each_kind_of_slide_gets_its_own_layout() {
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [
        {"layout": "title_only", "title": "A"},
        {"title": "B", "table": {"rows": [["1", "2"]]}},
        {"title": "C", "chart": {"kind": "line", "alt": "x", "series": [{"name": "s", "values": [1, 2]}]}}]}"#;
    let out = render(json.as_bytes(), &with(template()), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    for (n, kind) in [(1, "titleOnly"), (2, "tbl"), (3, "chart")] {
        let layouts =
            pkg.targets_by_type(&format!("/ppt/slides/slide{n}.xml"), ns::rel::SLIDE_LAYOUT);
        let layout = text(&pkg, &layouts[0]);
        assert!(
            layout.contains(&format!(r#"type="{kind}""#)),
            "{n}: {layout}"
        );
    }
}

#[test]
fn text_in_tables_and_charts_is_checked_against_what_is_behind_it() {
    // A light panel on the left, a dark one on the right.
    let block = |x: i64, color: &str| {
        format!(
            r#"{{"type": "shape", "x": {x}, "y": 130, "width": 420, "height": 300, "fill": "{color}", "alt": ""}}"#
        )
    };
    let warnings = |element: &str| {
        let json = format!(
            r##"{{"kheru": 1, "slides": [{{"layout": "title_only", "title": "T", "elements": [{}, {}, {element}]}}]}}"##,
            block(60, "#FFFFFF"),
            block(480, "#101010"),
        );
        let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
        out.warnings
            .into_iter()
            .filter(|w| w.message.contains("contrast"))
            .map(|w| (w.path, w.message))
            .collect::<Vec<_>>()
    };
    let table = |x: i64, cell: &str| {
        format!(
            r#"{{"type": "table", "x": {x}, "y": 160, "width": 380, "header": [["a", "b"]], "rows": [["c", {cell}]]}}"#
        )
    };
    let chart = |x: i64| {
        format!(
            r#"{{"type": "chart", "kind": "line", "alt": "x", "x": {x}, "y": 150, "width": 380, "height": 260, "series": [{{"name": "s", "values": [1, 2]}}]}}"#
        )
    };
    assert_eq!(warnings(&table(80, r#""d""#)), []);
    assert_eq!(warnings(&chart(80)), []);
    assert_eq!(warnings(&chart(500)).len(), 1);
    let cell = r##"{"type": "cell", "content": "d", "color": "#EEEEEE"}"##;
    let found = warnings(&table(80, cell));
    assert!(
        found.len() == 1 && found[0].1.contains("in row 2, column 2"),
        "{found:?}"
    );
    // The fill of the cell itself counts.
    let cell = r##"{"type": "cell", "content": "d", "color": "#EEEEEE", "fill": "#222222"}"##;
    assert_eq!(warnings(&table(80, cell)), []);
}

#[test]
fn a_slide_that_is_turned_is_checked_with_the_template_as_it_is_then() {
    let place = at(0, 0, 960, 540);
    let warned = |fill: &str| {
        let pkg = decorated(&block("Paper", &place, fill));
        let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [
            {"title": "Words", "tone": "dark", "elements": [{"type": "text",
             "content": "One", "x": 100, "y": 300, "width": 300, "height": 40}]}]}"#;
        let assets = with(pkg.write().unwrap());
        let out =
            render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
        out.warnings.iter().any(|w| w.message.contains("contrast"))
    };
    // A colour of the theme turns with the slide, another one stays light.
    assert!(!warned(
        r#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#
    ));
    assert!(warned(
        r#"<a:solidFill><a:srgbClr val="F5F5F5"/></a:solidFill>"#
    ));
}

#[test]
fn a_logo_does_not_shine_through_a_veil() {
    let pkg = decorated(&picture("Company logo", &at(800, 420, 90, 60), ""));
    let mut assets = with(pkg.write().unwrap());
    let dark = kheru_ooxml::image::solid_png(64, 36, [10, 14, 30, 255]);
    assets.insert("dark.png".into(), dark);
    let hidden = |shade: &str| {
        let json = format!(
            r#"{{"kheru": 1, "template": "company.pptx", "slides": [{{"title": "Words",
                "bullets": ["One"], "tone": "dark",
                "background_picture": {{"src": "dark.png"{shade}}}}}]}}"#
        );
        let out =
            render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml").contains("showMasterSp=\"0\"")
    };
    assert!(hidden(""));
    assert!(!hidden(r#", "shade": 0"#));
}

/// The first slide of a presentation in this template, and what is warned of.
fn first(pkg: &Package, slide: &str) -> (String, Vec<String>) {
    let json = format!(r#"{{"kheru": 1, "template": "company.pptx", "slides": [{slide}]}}"#);
    let assets = with(pkg.write().unwrap());
    let out =
        render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    (
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml"),
        out.warnings.into_iter().map(|w| w.message).collect(),
    )
}

#[test]
fn titles_a_template_fills_stay_readable_on_a_turned_slide() {
    // LOGO is a dark grey picture.
    let fills = [
        r#"<a:solidFill><a:srgbClr val="202020"/></a:solidFill>"#,
        r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="50000"><a:srgbClr val="202020"/></a:gs><a:gs pos="100000"><a:srgbClr val="303030"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        r#"<a:blipFill><a:blip r:embed="LOGO"/><a:tile/></a:blipFill>"#,
    ];
    for fill in fills {
        let mut pkg = decorated("");
        let dark = kheru_ooxml::image::solid_png(30, 20, [20, 20, 20, 255]);
        pkg.put("/ppt/media/ink.png", "image/png", dark).unwrap();
        // The letters of every title have this fill.
        let layouts: Vec<String> = pkg
            .names()
            .filter(|n| n.starts_with("/ppt/slideLayouts/slideLayout"))
            .map(str::to_owned)
            .collect();
        for layout in layouts {
            let id = pkg.relate(&layout, ns::rel::IMAGE, "/ppt/media/ink.png");
            change(&mut pkg, &layout, |xml| {
                let Some(title) = xml.find("type=\"title\"") else {
                    return xml;
                };
                let end = "</a:solidFill>";
                let at = |what: &str| title + xml[title..].find(what).unwrap();
                let (from, to) = (at("<a:solidFill>"), at(end) + end.len());
                format!(
                    "{}{}{}",
                    &xml[..from],
                    fill.replace("LOGO", &id),
                    &xml[to..]
                )
            });
        }
        let title = |tone: &str| {
            let s = format!(r#"{{"title": "Words", "bullets": ["One"]{tone}}}"#);
            let (xml, warnings) = first(&pkg, &s);
            assert_eq!(warnings, Vec::<String>::new(), "{fill}");
            let from = xml.find("type=\"title\"").unwrap();
            xml[from..from + xml[from..].find("Words").unwrap()].contains("<a:solidFill>")
        };
        // As the template has it, unless that could not be read.
        assert!(!title(""), "{fill}");
        assert!(title(r#", "tone": "dark""#), "{fill}");
    }
}

#[test]
fn a_box_of_the_template_counts_for_the_text_in_it() {
    // Every title stands in a dark box and is white.
    let mut pkg = decorated("");
    let layouts: Vec<String> = pkg
        .names()
        .filter(|n| n.starts_with("/ppt/slideLayouts/slideLayout"))
        .map(str::to_owned)
        .collect();
    for layout in layouts {
        change(&mut pkg, &layout, |xml| {
            let Some(title) = xml.find("type=\"title\"") else {
                return xml;
            };
            let end = title + xml[title..].find("</p:spPr>").unwrap();
            let (head, rest) = xml.split_at(end);
            let dark = r#"<a:solidFill><a:srgbClr val="202020"/></a:solidFill>"#;
            let from = rest.find("<a:solidFill>").unwrap();
            let to = rest.find("</a:solidFill>").unwrap() + "</a:solidFill>".len();
            let white = dark.replace("202020", "FFFFFF");
            format!("{head}{dark}{}{white}{}", &rest[..from], &rest[to..])
        });
    }
    for more in ["", r##", "background": "#F4F4F4""##] {
        let (xml, warnings) = first(&pkg, &format!(r#"{{"title": "Words"{more}}}"#));
        assert_eq!(warnings, Vec::<String>::new(), "{more}");
        assert!(!xml.contains("<a:rPr><a:solidFill>"), "{xml}");
    }
}

#[test]
fn artwork_of_a_template_over_a_picture_is_looked_at() {
    // A light bar at the top of the slide, where the title is, and a picture
    // that is dark everywhere.
    let bar = r#"<a:solidFill><a:srgbClr val="F5F5F5"/></a:solidFill>"#;
    let mut assets = with(
        decorated(&block("Bar", &at(0, 0, 960, 110), bar))
            .write()
            .unwrap(),
    );
    let dark = kheru_ooxml::image::solid_png(64, 36, [10, 14, 30, 255]);
    assets.insert("dark.png".into(), dark);
    let json = r#"{"kheru": 1, "template": "company.pptx", "slides": [{"title": "Words",
        "bullets": ["One"], "background_picture": {"src": "dark.png", "shade": 0}}]}"#;
    let out =
        render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    let run = |word: &str| {
        let end = xml.find(&format!("<a:t>{word}")).unwrap();
        &xml[xml[..end].rfind("<a:r>").unwrap()..end]
    };
    assert!(!run("Words").contains("solidFill"), "{xml}");
    assert!(run("One").contains("bg1"), "{xml}");
}

#[test]
fn pictures_in_letters_do_not_take_all_the_time() {
    let mut pkg = decorated("");
    let master = "/ppt/slideMasters/slideMaster1.xml";
    let large = kheru_ooxml::image::solid_png(6000, 6000, [20, 20, 20, 255]);
    let mut levels = String::new();
    for i in 1..=9 {
        let name = format!("/ppt/media/ink{i}.png");
        pkg.put(&name, "image/png", large.clone()).unwrap();
        let id = pkg.relate(master, ns::rel::IMAGE, &name);
        levels.push_str(&format!(
            r#"<a:lvl{i}pPr><a:defRPr><a:blipFill><a:blip r:embed="{id}"/><a:tile/></a:blipFill></a:defRPr></a:lvl{i}pPr>"#
        ));
    }
    change(&mut pkg, master, |xml| {
        let from = xml.find("<p:otherStyle>").unwrap() + "<p:otherStyle>".len();
        let to = xml.find("</p:otherStyle>").unwrap();
        format!("{}{levels}{}", &xml[..from], &xml[to..])
    });
    let begun = std::time::Instant::now();
    let (_, warnings) = first(&pkg, r#"{"title": "Words"}"#);
    assert_eq!(warnings, Vec::<String>::new());
    // One of them alone takes as long when it is looked at.
    assert!(begun.elapsed() < std::time::Duration::from_secs(5));
}

/// A design with three variants, the second also for slides of 4:3. Each
/// is a presentation of its own, with a size that tells them apart.
fn design_with_variants() -> Vec<u8> {
    use kheru_ooxml::{Limits as Most, ns, opc::Package};
    const MANAGER: &str = "application/vnd.openxmlformats-officedocument.thememanager+xml";
    let deck = |size: &str, accent: &str| {
        let doc = json!({"kheru": 1, "size": size, "theme": {"colors": {"accent1": accent}}, "slides": [{"title": "x"}]});
        let out = kheru::render(
            doc.to_string().as_bytes(),
            &kheru::Assets::new(),
            &kheru::Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{f}"));
        Package::read(&out.pptx, &Most::default()).unwrap()
    };
    let mut all = deck("16:9", "#7A1101");
    let manager =
        "<t:themeManager xmlns:t=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/>";
    all.put_xml("/ppt/theme/themeManager.xml", MANAGER, manager.into())
        .unwrap();
    for (dir, size, accent) in [
        ("/v1", "16:9", "#7A2202"),
        ("/v2", "4:3", "#7A2202"),
        ("/v3", "16:9", "#7A3303"),
    ] {
        let one = deck(size, accent);
        for (name, part) in one.parts() {
            let new = format!("{dir}{name}");
            all.put(&new, &part.content_type, part.data.clone())
                .unwrap();
            for r in one.rels(name).into_iter().flat_map(|r| r.iter()) {
                let mut r = r.clone();
                if r.target.starts_with('/') {
                    r.target = format!("{dir}{}", r.target);
                }
                let id = all.rels_mut(&new).add(&r.rel_type, &r.target, r.external);
                let rels = all.rels_mut(&new);
                for x in rels.iter_mut().filter(|x| x.id == id) {
                    x.id = format!("new-{}", r.id);
                }
            }
            for r in all.rels_mut(&new).iter_mut() {
                r.id = r.id.trim_start_matches("new-").to_owned();
            }
        }
        all.put_xml(
            &format!("{dir}/ppt/theme/themeManager.xml"),
            MANAGER,
            manager.into(),
        )
        .unwrap();
    }
    let list = "/themeVariants/themeVariantManager.xml";
    let mut entries = String::new();
    all.put_xml(
        list,
        "application/vnd.ms-office.themeVariantManager+xml",
        "<a/>".into(),
    )
    .unwrap();
    for (dir, vid, cx) in [
        ("", "A", 12_192_000),
        ("/v1", "B", 12_192_000),
        ("/v2", "B", 9_144_000),
        ("/v3", "C", 12_192_000),
    ] {
        let id = all.relate(
            list,
            ns::rel::OFFICE_DOCUMENT,
            &format!("{dir}/ppt/theme/themeManager.xml"),
        );
        entries += &format!(
            "<t:themeVariant name=\"x\" vid=\"{{{vid}}}\" cx=\"{cx}\" cy=\"6858000\" r:id=\"{id}\"/>"
        );
    }
    let xml = format!(
        "<t:themeVariantManager xmlns:t=\"http://schemas.microsoft.com/office/thememl/2012/main\" xmlns:r=\"{}\"><t:themeVariantLst>{entries}</t:themeVariantLst></t:themeVariantManager>",
        ns::R
    );
    all.put_xml(
        list,
        "application/vnd.ms-office.themeVariantManager+xml",
        xml,
    )
    .unwrap();
    all.rels_mut("/").retain(|_| false);
    all.relate("/", ns::rel::OFFICE_DOCUMENT, "/ppt/theme/themeManager.xml");
    all.relate(
        "/",
        "http://schemas.microsoft.com/office/2011/relationships/themeVariants",
        list,
    );
    all.write().unwrap()
}

#[test]
fn a_variant_of_a_design_is_chosen_by_number_and_size() {
    let file = design_with_variants();
    let run = |file: &[u8], more: Value| {
        let mut doc = json!({"kheru": 1, "template": "d.thmx", "slides": [{"title": "It works"}]});
        for (k, v) in more.as_object().unwrap() {
            doc[k] = v.clone();
        }
        let mut assets = kheru::Assets::new();
        assets.insert("d.thmx".into(), file.to_vec());
        kheru::render(
            doc.to_string().as_bytes(),
            &assets,
            &kheru::Limits::default(),
        )
    };
    for (more, accent, wide, warnings) in [
        (json!({}), "7A1101", "12192000", 0),
        (json!({"variant": 1}), "7A1101", "12192000", 0),
        (json!({"variant": 2}), "7A2202", "12192000", 0),
        (json!({"variant": 2, "size": "4:3"}), "7A2202", "9144000", 0),
        (json!({"variant": 3}), "7A3303", "12192000", 0),
        // There is none of that size: told, and the usual one taken.
        (
            json!({"variant": 3, "size": "4:3"}),
            "7A3303",
            "12192000",
            1,
        ),
    ] {
        let out = run(&file, more.clone()).unwrap_or_else(|f| panic!("{more}: {f}"));
        assert_eq!(out.warnings.len(), warnings, "{more}: {:?}", out.warnings);
        let pkg = common::sound(&out.pptx);
        let all: String = pkg
            .parts()
            .filter(|(n, _)| n.ends_with(".xml"))
            .map(|(_, p)| String::from_utf8_lossy(&p.data).into_owned())
            .collect();
        assert!(
            all.contains(accent) && all.contains(&format!("cx=\"{wide}\"")),
            "{more}"
        );
        // The others are left behind.
        for other in ["7A1101", "7A2202", "7A3303"] {
            assert!(other == accent || !all.contains(other), "{more}: {other}");
        }
    }
    for number in [0, 4] {
        let p = run(&file, json!({"variant": number})).unwrap_err().problems;
        assert!(p.len() == 1 && p[0].path == "/variant", "{p:?}");
        assert!(p[0].hint.as_ref().unwrap().contains("1 to 3"), "{p:?}");
    }
    let plain = kheru::render(
        br#"{"kheru": 1, "slides": [{"title": "x"}]}"#,
        &kheru::Assets::new(),
        &kheru::Limits::default(),
    )
    .unwrap()
    .pptx;
    let p = run(&plain, json!({"variant": 1})).unwrap_err().problems;
    assert!(p[0].message.contains("no variants"), "{p:?}");
}
