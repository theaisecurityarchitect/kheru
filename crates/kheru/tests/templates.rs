//! Presentations written into a template: a file whose master, layouts,
//! colours and fonts are kept, and whose slides are replaced.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::{Package, ROOT};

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
