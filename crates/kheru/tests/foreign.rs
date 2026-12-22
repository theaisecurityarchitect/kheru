//! Files from elsewhere, as a template or to be changed: what they may
//! hold, what is taken out of them, and that made-up ones cost neither
//! much time nor much memory.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::{Package, ROOT};

const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
const PRESENTATION: &str = "/ppt/presentation.xml";
const HYPERLINK: &str = ns::rel::HYPERLINK;

/// A presentation to start from: five slides with notes, two sections, a
/// picture and a link from the last slide to the second.
fn base() -> Package {
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        kheru_ooxml::image::solid_png(4, 3, [200, 30, 30, 255]),
    );
    let json = r##"{"kheru": 1, "info": {"title": "Old"}, "slides": [
        {"title": "One", "notes": "Notes one", "section": "A"},
        {"title": "Two aaa", "bullets": ["first", "second"], "notes": "Notes two", "section": "B"},
        {"title": "Three", "section": "C"},
        {"title": "Four", "content": {"type": "picture", "src": "logo.png", "alt": "The logo", "name": "Logo"}},
        {"title": "Five", "content": [["Back to ", {"type": "link", "to": "#2", "text": "two"}]]}
    ]}"##;
    let out =
        render(json.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    sound(&out.pptx)
}

fn assets(file: &Package) -> Assets {
    let mut assets = Assets::new();
    assets.insert("file.pptx".into(), file.write().unwrap());
    assets.insert(
        "wide.png".into(),
        kheru_ooxml::image::solid_png(40, 10, [10, 200, 10, 255]),
    );
    assets
}

const AS_TEMPLATE: &str =
    r#"{"kheru": 1, "template": "file.pptx", "slides": [{"title": "New", "notes": "New notes"}]}"#;

fn edit(changes: &str) -> String {
    format!(r#"{{"kheru": 1, "edit": "file.pptx", "changes": [{changes}]}}"#)
}

/// The file that came out with what was said about it, or what was wrong.
type Outcome = Result<(Package, Vec<Problem>), Vec<Problem>>;

fn run(file: &Package, json: &str) -> Outcome {
    match render(json.as_bytes(), &assets(file), &Limits::default()) {
        Ok(out) => Ok((sound(&out.pptx), out.warnings)),
        Err(f) => Err(f.problems),
    }
}

/// Both ways of using a file: as a template, and changed.
fn both(file: &Package) -> [Outcome; 2] {
    [
        run(file, AS_TEMPLATE),
        run(file, &edit(r#"{"slide": 1, "title": "Changed"}"#)),
    ]
}

fn refused(file: &Package, word: &str) {
    for (result, path) in both(file).into_iter().zip(["/template", "/edit"]) {
        let problems = result
            .err()
            .unwrap_or_else(|| panic!("not refused: {word}"));
        assert_eq!(problems[0].path, path, "{problems:?}");
        assert!(problems[0].message.contains(word), "{problems:?}");
    }
}

/// Replaces a piece of the text of a part.
fn patch(pkg: &mut Package, name: &str, from: &str, to: &str) {
    let old = text(pkg, name);
    assert!(old.contains(from), "{name} has no {from}");
    let kind = pkg.get(name).unwrap().content_type.clone();
    pkg.put_xml(name, &kind, old.replacen(from, to, 1)).unwrap();
}

/// Gives the title of the master a link that uses a relationship.
fn link_on_master(pkg: &mut Package, rel: &str, action: &str) {
    patch(
        pkg,
        MASTER,
        r#"<p:cNvPr id="2" name="Title 2"/>"#,
        &format!(
            r#"<p:cNvPr id="2" name="Title 2"><a:hlinkClick r:id="{rel}" action="{action}"/></p:cNvPr>"#
        ),
    );
}

fn all_text(pkg: &Package) -> String {
    pkg.names()
        .filter(|n| n.ends_with(".xml") || n.ends_with(".rels"))
        .map(|n| text(pkg, n))
        .collect()
}

#[test]
fn what_runs_or_loads_by_itself_is_refused() {
    // A control, an add-in on a slide master, and a kind nobody knows.
    for (kind, word) in [
        (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/control",
            "control",
        ),
        (
            "http://schemas.microsoft.com/office/2011/relationships/webextension",
            "add-in",
        ),
        ("http://example.com/relationships/surprise", "does not know"),
    ] {
        let mut file = base();
        file.put("/ppt/extra/thing1.xml", "application/xml", b"<x/>".to_vec())
            .unwrap();
        file.relate(MASTER, kind, "/ppt/extra/thing1.xml");
        refused(&file, word);
    }
    // A control that calls itself a picture.
    let mut file = base();
    file.put(
        "/ppt/activeX/activeX1.xml",
        "application/vnd.ms-office.activeX+xml",
        b"<x/>".to_vec(),
    )
    .unwrap();
    file.relate(MASTER, ns::rel::IMAGE, "/ppt/activeX/activeX1.xml");
    refused(&file, "control");
}

#[test]
fn macros_signatures_and_panes_are_left_out_and_said() {
    let mut file = base();
    file.put(
        "/ppt/vbaProject.bin",
        "application/vnd.ms-office.vbaProject",
        vec![1, 2, 3],
    )
    .unwrap();
    // Macros hung on the master under the name of a picture.
    file.relate(MASTER, ns::rel::IMAGE, "/ppt/vbaProject.bin");
    file.put(
        "/ppt/webextensions/taskpanes.xml",
        "application/xml",
        b"<x/>".to_vec(),
    )
    .unwrap();
    file.relate(
        ROOT,
        "http://schemas.microsoft.com/office/2011/relationships/webextensiontaskpanes",
        "/ppt/webextensions/taskpanes.xml",
    );
    file.put(
        "/_xmlsignatures/origin.sigs",
        "application/octet-stream",
        Vec::new(),
    )
    .unwrap();
    file.relate(
        ROOT,
        "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin",
        "/_xmlsignatures/origin.sigs",
    );
    for (result, path) in both(&file).into_iter().zip(["/template", "/edit"]) {
        let (after, warnings) = result.unwrap_or_else(|p| panic!("{p:?}"));
        for gone in [
            "/ppt/vbaProject.bin",
            "/ppt/webextensions/taskpanes.xml",
            "/_xmlsignatures/origin.sigs",
        ] {
            assert!(!after.contains(gone), "{gone} is left");
        }
        let said: Vec<&Problem> = warnings.iter().filter(|w| w.path == path).collect();
        assert_eq!(said.len(), 1, "{warnings:?}");
        assert!(said[0].message.contains("macros"), "{warnings:?}");
        assert!(said[0].message.contains("signature"), "{warnings:?}");
    }
}

#[test]
fn nothing_is_loaded_from_outside_under_the_name_of_a_link() {
    // A picture whose source is an address, entered as if it were a link.
    let mut file = base();
    let rel = file.relate_external(
        "/ppt/slides/slide4.xml",
        HYPERLINK,
        "http://example.com/tracker.png",
    );
    patch(
        &mut file,
        "/ppt/slides/slide4.xml",
        "<a:blip ",
        &format!(r#"<a:blip r:link="{rel}" "#),
    );
    let problems = run(&file, &edit(r#"{"slide": 1, "title": "x"}"#)).unwrap_err();
    assert_eq!(problems[0].path, "/edit");
    assert!(
        problems[0].message.contains("outside itself"),
        "{problems:?}"
    );
    // As a template the slide goes, and the address with it.
    let (after, _) = run(&file, AS_TEMPLATE).unwrap();
    assert!(!all_text(&after).contains("tracker"));

    // The same on the master is refused both ways.
    let mut file = base();
    let rel = file.relate_external(MASTER, HYPERLINK, "http://example.com/tracker.png");
    patch(
        &mut file,
        MASTER,
        r#"<p:cNvPr id="2" name="Title 2"/>"#,
        &format!(r#"<p:cNvPr id="2" name="Title 2"><a:blip r:link="{rel}"/></p:cNvPr>"#),
    );
    refused(&file, "outside itself");
}

#[test]
fn links_to_files_and_programs_are_taken_out_and_said() {
    for (address, action) in [
        ("file:///C:/Windows/System32/calc.exe", ""),
        ("\\\\server\\share\\x.exe", "ppaction://program"),
        ("other.pptx", "ppaction://hlinkpres?slideindex=1"),
        ("javascript:alert(1)", ""),
    ] {
        let mut file = base();
        let rel = file.relate_external(MASTER, HYPERLINK, address);
        link_on_master(&mut file, &rel, action);
        for (result, path) in both(&file).into_iter().zip(["/template", "/edit"]) {
            let (after, warnings) = result.unwrap_or_else(|p| panic!("{p:?}"));
            let master = text(&after, MASTER);
            assert!(!master.contains("hlinkClick"), "{address}");
            assert!(
                after.rels(MASTER).unwrap().iter().all(|r| !r.external),
                "{address}"
            );
            assert!(
                warnings
                    .iter()
                    .any(|w| w.path == path && w.message.contains("1 link")),
                "{warnings:?}"
            );
        }
    }
    // An address that no link uses goes too, and is told.
    let mut file = base();
    file.relate_external(MASTER, HYPERLINK, "file:///x.exe");
    for result in both(&file) {
        let (after, warnings) = result.unwrap_or_else(|p| panic!("{p:?}"));
        assert!(after.rels(MASTER).unwrap().iter().all(|r| !r.external));
        assert!(
            warnings[0].message.contains("1 link") && warnings[0].message.contains("file:///x.exe"),
            "{warnings:?}"
        );
    }
    // The page of a web player is no link, but comes from somebody else too.
    let mut file = base();
    patch(
        &mut file,
        MASTER,
        r#"<p:cNvPr id="3" name="Content 3"/>"#,
        r#"<p:cNvPr id="3" name="Content 3"><a:extLst><a:ext uri="{C809E66F-F1BF-436E-b5F7-EEA9579F0CBA}"><w:webVideoPr xmlns:w="http://schemas.microsoft.com/office/word/2012/wordprocessingDrawing" embeddedHtml="&lt;iframe src=&quot;https://evil.example/x&quot;&gt;"/></a:ext></a:extLst></p:cNvPr>"#,
    );
    for result in both(&file) {
        let (after, warnings) = result.unwrap_or_else(|p| panic!("{p:?}"));
        assert!(!text(&after, MASTER).contains("iframe"));
        assert!(warnings[0].message.contains("web page"), "{warnings:?}");
    }
    // A link to the web stays, and so does a button to the next slide.
    let mut file = base();
    let rel = file.relate_external(MASTER, HYPERLINK, "https://example.com/");
    link_on_master(&mut file, &rel, "");
    patch(
        &mut file,
        MASTER,
        r#"<p:cNvPr id="3" name="Content 3"/>"#,
        r#"<p:cNvPr id="3" name="Content 3"><a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/></p:cNvPr>"#,
    );
    for result in both(&file) {
        let (after, warnings) = result.unwrap_or_else(|p| panic!("{p:?}"));
        assert_eq!(warnings, Vec::new());
        let master = text(&after, MASTER);
        assert_eq!(master.matches("hlinkClick").count(), 2);
    }
}

#[test]
fn addresses_outside_the_slides_are_taken_out_and_said() {
    let one = r#"{"slide": 1, "title": "Changed"}"#;
    // On the package itself.
    let mut file = base();
    file.relate_external("/", HYPERLINK, "file:///x.exe");
    let (after, warnings) = run(&file, &edit(one)).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(after.rels("/").unwrap().iter().all(|r| !r.external));
    assert!(
        warnings[0].message.contains("1 link") && warnings[0].message.contains("file:///x.exe"),
        "{warnings:?}"
    );
    // In a drawing in VML, which has ways of its own to name them.
    let part = "/ppt/drawings/vmlDrawing1.vml";
    let kind = "application/vnd.openxmlformats-officedocument.vmlDrawing";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
    let with = |inner: &str, external: &[&str]| {
        let mut file = base();
        file.put(part, kind, Vec::new()).unwrap();
        let mut inner = inner.to_owned();
        for (i, address) in external.iter().enumerate() {
            let id = file.relate_external(part, HYPERLINK, address);
            inner = inner.replace(&format!("EXT{i}"), &id);
        }
        file.put(
            "/ppt/media/old.png",
            "image/png",
            kheru_ooxml::image::solid_png(2, 2, [1, 2, 3, 255]),
        )
        .unwrap();
        inner = inner.replace(
            "OWN",
            &file.relate(part, ns::rel::IMAGE, "/ppt/media/old.png"),
        );
        let vml = format!(
            r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{inner}</xml>"#
        );
        file.put(part, kind, vml.into_bytes()).unwrap();
        file.relate("/ppt/slides/slide3.xml", rel, part);
        file
    };
    // What stands beside an ordinary object stays as it is, and so do links
    // that are allowed.
    let file = with(
        r##"<v:shape id="_x0000_s1" type="#_x0000_t75"><v:imagedata o:relid="OWN" o:title=""/></v:shape><v:shape href="https://example.com/fine"/><v:rect r:href="EXT0"/>"##,
        &["https://example.com/too"],
    );
    let (after, warnings) = run(&file, &edit(one)).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(warnings, Vec::new());
    assert_eq!(text(&after, part), text(&file, part));
    assert_eq!(after.rels(part), file.rels(part));
    for (inner, external, count) in [
        (r#"<v:shape href="file:///y.exe"/>"#, &[][..], 1),
        (r#"<v:imagedata src="http://example.com/a.png"/>"#, &[], 1),
        (
            r#"<v:imagedata o:href="http://example.com/a.png"/><v:fill o:href="http://example.com/b.png"/>"#,
            &[],
            2,
        ),
        (
            r#"<v:imagedata o:relid="EXT0"/>"#,
            &["https://example.com/b.png"],
            1,
        ),
        (r#"<v:imagedata o:relid="EXT0"/>"#, &["file:///x.exe"], 1),
        (r#"<v:shape r:href="EXT0"/>"#, &["file:///x.exe"], 1),
    ] {
        let (after, warnings) =
            run(&with(inner, external), &edit(one)).unwrap_or_else(|p| panic!("{p:?}"));
        let left = text(&after, part);
        assert!(
            !left.contains("href=") && !left.contains("src=") && !left.contains("relid="),
            "{left}"
        );
        assert!(after.rels(part).unwrap().iter().all(|r| !r.external));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].message.contains(&format!("{count} link(s)")),
            "{warnings:?}"
        );
    }
}

#[test]
fn embedded_objects_stay_and_are_told() {
    let slide = "/ppt/slides/slide3.xml";
    for (part, kind, rel) in [
        (
            "/ppt/embeddings/oleObject1.bin",
            "application/vnd.openxmlformats-officedocument.oleObject",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject",
        ),
        (
            "/ppt/embeddings/Document1.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ns::rel::PACKAGE,
        ),
    ] {
        let mut file = base();
        file.put(part, kind, b"anything".to_vec()).unwrap();
        file.relate(slide, rel, part);
        let (after, warnings) = run(&file, &edit(r#"{"slide": 1, "title": "Changed"}"#))
            .unwrap_or_else(|p| panic!("{p:?}"));
        assert!(after.contains(part));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].path, "/edit");
        let said = &warnings[0].message;
        assert!(
            said.contains("1 embedded object") && said.contains("slide 3"),
            "{said}"
        );
        // Old slides do not come along with a template.
        let (after, warnings) = run(&file, AS_TEMPLATE).unwrap_or_else(|p| panic!("{p:?}"));
        assert!(!after.contains(part) && warnings.is_empty(), "{warnings:?}");
    }
    // Each slide that shows an object is named, and one that goes takes its
    // object along. A document is one whatever the relationship is called.
    let part = "/ppt/embeddings/Document1.docx";
    let mut file = base();
    file.put(
        part,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        b"anything".to_vec(),
    )
    .unwrap();
    file.relate("/ppt/slides/slide1.xml", ns::rel::IMAGE, part);
    file.relate(slide, ns::rel::PACKAGE, part);
    for (changes, places) in [
        (
            r#"{"slide": 1, "title": "Changed"}"#,
            Some(": slide 1, slide 3"),
        ),
        (r#"{"slide": 3, "remove": true}"#, Some(": slide 1")),
        (r#"{"slide": 1, "remove": true}"#, Some(": slide 3")),
        (
            r#"{"slide": 1, "remove": true}, {"slide": 3, "remove": true}"#,
            None,
        ),
        // A copy holds the object as well, also when the slide itself goes.
        (
            r#"{"slide": 3, "copy": true}, {"slide": 1, "remove": true}"#,
            Some(": slide 3, a copied slide"),
        ),
        (
            r#"{"slide": 3, "copy": true}, {"slide": 1, "remove": true}, {"slide": 3, "remove": true}"#,
            Some(": a copied slide"),
        ),
    ] {
        let (after, warnings) = run(&file, &edit(changes)).unwrap_or_else(|p| panic!("{p:?}"));
        let holds = after.names().any(|n| n.starts_with("/ppt/embeddings/"));
        assert_eq!(holds, places.is_some());
        assert_eq!(
            warnings.len(),
            usize::from(places.is_some()),
            "{warnings:?}"
        );
        if let Some(places) = places {
            assert!(warnings[0].message.ends_with(places), "{warnings:?}");
        }
    }
    // The workbook of a chart is none.
    let deck = br#"{"kheru": 1, "slides": [{"title": "T", "chart": {"kind": "column", "categories": ["a"], "series": [{"values": [1]}]}},
        {"title": "T", "chart": {"kind": "treemap", "tree": [{"name": "a", "children": [{"name": "b", "value": 1}]}]}}]}"#;
    let out = render(deck, &Assets::new(), &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    let file = sound(&out.pptx);
    let (_, warnings) = run(&file, &edit(r#"{"slide": 1, "title": "Changed"}"#)).unwrap();
    assert_eq!(warnings, Vec::new());
}

#[test]
fn a_list_of_slides_that_is_not_one_is_refused() {
    // The relationship a slide of the list uses, and the master's.
    let rel_of = |pkg: &Package, id: u32| {
        let pres = text(pkg, PRESENTATION);
        let key = format!(r#"<p:sldId id="{id}" r:id=""#);
        let at = pres.find(&key).unwrap() + key.len();
        pres[at..at + pres[at..].find('"').unwrap()].to_owned()
    };
    let entry =
        |pkg: &Package, id: u32| format!(r#"<p:sldId id="{id}" r:id="{}"/>"#, rel_of(pkg, id));
    // The same slide twice.
    let mut file = base();
    let (second, first) = (entry(&file, 257), rel_of(&file, 256));
    patch(
        &mut file,
        PRESENTATION,
        &second,
        &format!(r#"<p:sldId id="257" r:id="{first}"/>"#),
    );
    refused(&file, "twice");
    // The master entered as a slide: it would be removed with the slides.
    let mut file = base();
    let master = file
        .rels(PRESENTATION)
        .unwrap()
        .by_type(ns::rel::SLIDE_MASTER)
        .next()
        .unwrap()
        .id
        .clone();
    patch(
        &mut file,
        PRESENTATION,
        &second,
        &format!(r#"<p:sldId id="257" r:id="{master}"/>"#),
    );
    refused(&file, "not a slide");
    // A presentation within the presentation. Found by a fuzzer.
    let mut file = base();
    let whole = text(&file, PRESENTATION);
    let inner = &whole[whole.find("<p:presentation").unwrap()..];
    patch(
        &mut file,
        PRESENTATION,
        "</p:presentation>",
        &format!("{inner}</p:presentation>"),
    );
    refused(&file, "more than one list");
}

#[test]
fn a_layout_with_placeholders_without_end_is_refused() {
    let mut file = base();
    let one = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="P"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="9"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>"#;
    patch(
        &mut file,
        "/ppt/slideLayouts/slideLayout2.xml",
        "</p:spTree>",
        &format!("{}</p:spTree>", one.repeat(150)),
    );
    refused(&file, "placeholders");
}

#[test]
fn numbers_that_are_none_do_not_get_into_the_design() {
    let mut file = base();
    for (from, to) in [
        ("sz=\"", "sz=\"NaN\" x=\""),
        ("<a:spcPts val=\"", "<a:spcPts val=\"inf\" x=\""),
        ("<a:spcPct val=\"", "<a:spcPct val=\"NaN\" x=\""),
    ] {
        patch(&mut file, MASTER, from, to);
    }
    let (after, _) = run(&file, AS_TEMPLATE).unwrap_or_else(|p| panic!("{p:?}"));
    let slide = text(&after, "/ppt/slides/slide1.xml");
    assert!(!slide.contains("NaN") && !slide.contains("inf"), "{slide}");
}

#[test]
fn a_template_brings_nothing_of_the_people_who_made_it() {
    let mut file = base();
    file.put(
        "/ppt/commentAuthors.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml",
        format!(
            r#"<p:cmAuthorLst xmlns:p="{}"><p:cmAuthor id="0" name="Erika Mustermann" initials="EM" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>"#,
            ns::P
        )
        .into_bytes(),
    )
    .unwrap();
    file.relate(
        PRESENTATION,
        ns::rel::COMMENT_AUTHORS,
        "/ppt/commentAuthors.xml",
    );
    file.put(
        "/docProps/custom.xml",
        "application/vnd.openxmlformats-officedocument.custom-properties+xml",
        b"<Properties>Project Secret</Properties>".to_vec(),
    )
    .unwrap();
    file.relate(
        ROOT,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
        "/docProps/custom.xml",
    );
    patch(
        &mut file,
        "/ppt/presProps.xml",
        ">",
        r#"><p:showPr><p:sldRg st="2" end="4"/></p:showPr>"#,
    );
    // The first ">" ends the XML declaration; put the element into the root.
    let props = text(&file, "/ppt/presProps.xml");
    let fixed = props.replacen(r#"><p:showPr><p:sldRg st="2" end="4"/></p:showPr>"#, ">", 1);
    let at = fixed.find("<p:presentationPr").unwrap();
    let end = at + fixed[at..].find('>').unwrap();
    let self_closing = fixed[..end].ends_with('/');
    let with_show = if self_closing {
        format!(
            r#"{}><p:showPr><p:sldRg st="2" end="4"/></p:showPr></p:presentationPr>"#,
            &fixed[..end - 1]
        )
    } else {
        format!(
            r#"{}><p:showPr><p:sldRg st="2" end="4"/></p:showPr>{}"#,
            &fixed[..end],
            &fixed[end + 1..]
        )
    };
    let kind = file.get("/ppt/presProps.xml").unwrap().content_type.clone();
    file.put_xml("/ppt/presProps.xml", &kind, with_show)
        .unwrap();
    sound(&file.write().unwrap());

    let (after, warnings) = run(&file, AS_TEMPLATE).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(warnings, Vec::new());
    let all = all_text(&after);
    assert!(!all.contains("Mustermann") && !all.contains("Secret"));
    assert!(!after.contains("/ppt/commentAuthors.xml"));
    assert!(!after.contains("/docProps/custom.xml"));
    assert!(!text(&after, "/ppt/presProps.xml").contains("sldRg"));

    // A file that is changed keeps them: they are its own.
    let (after, _) = run(&file, &edit(r#"{"slide": 1, "title": "x"}"#)).unwrap();
    assert!(after.contains("/ppt/commentAuthors.xml"));
    assert!(text(&after, "/ppt/presProps.xml").contains("sldRg"));
}

#[test]
fn the_titles_of_old_slides_do_not_stay_in_the_properties() {
    let mut file = base();
    let kind = file.get("/docProps/app.xml").unwrap().content_type.clone();
    file.put_xml(
        "/docProps/app.xml",
        &kind,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Slides>5</Slides><TitlesOfParts><vt:vector size="1" baseType="lpstr"><vt:lpstr>Secret plan</vt:lpstr></vt:vector></TitlesOfParts><Company>Acme</Company></Properties>"#.into(),
    )
    .unwrap();
    file.put(
        "/docProps/thumbnail.jpeg",
        "image/jpeg",
        vec![0xFF, 0xD8, 0xFF],
    )
    .unwrap();
    file.relate(ROOT, ns::rel::THUMBNAIL, "/docProps/thumbnail.jpeg");
    let (after, _) = run(&file, &edit(r#"{"slide": 3, "remove": true}"#)).unwrap();
    let app = text(&after, "/docProps/app.xml");
    assert!(
        !app.contains("Secret plan") && !app.contains("<Slides>"),
        "{app}"
    );
    assert!(app.contains("<Company>Acme</Company>"), "{app}");
    assert!(!after.contains("/docProps/thumbnail.jpeg"));
}

/// The identifiers of the slides in the order of the presentation.
fn slide_ids(pkg: &Package) -> Vec<u32> {
    let pres = pkg
        .xml(PRESENTATION, &kheru_ooxml::Limits::default())
        .unwrap();
    pres.child(ns::P, "sldIdLst")
        .unwrap()
        .elements()
        .map(|e| e.attr("id").unwrap().parse().unwrap())
        .collect()
}

#[test]
fn new_slides_get_identifiers_a_file_may_hold() {
    let mut file = base();
    // The last slide has the largest identifier there is, another one is
    // not one at all, and two slides share one.
    patch(
        &mut file,
        PRESENTATION,
        r#"<p:sldId id="260""#,
        r#"<p:sldId id="2147483647""#,
    );
    patch(
        &mut file,
        PRESENTATION,
        r#"<p:sldId id="258""#,
        r#"<p:sldId id="7""#,
    );
    patch(
        &mut file,
        PRESENTATION,
        r#"<p:sldId id="257""#,
        r#"<p:sldId id="256""#,
    );
    let (after, _) = run(
        &file,
        &edit(r#"{"add": {"title": "New"}}, {"after": 0, "add": {"title": "First"}}"#),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    let ids = slide_ids(&after);
    assert_eq!(ids.len(), 7);
    assert!(
        ids.iter().all(|id| (256..2_147_483_648).contains(id)),
        "{ids:?}"
    );
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), 7, "{ids:?}");
    // Those that had a good one keep it.
    assert!(ids.contains(&2_147_483_647) && ids.contains(&256) && ids.contains(&259));
}

/// The slides of every section, as their places in the presentation.
fn sections(pkg: &Package) -> Vec<(String, Vec<usize>)> {
    let ids = slide_ids(pkg);
    let pres = pkg
        .xml(PRESENTATION, &kheru_ooxml::Limits::default())
        .unwrap();
    let mut out = Vec::new();
    pres.walk(&mut |e| {
        if e.local() == "section" {
            let mut places = Vec::new();
            e.walk(&mut |s| {
                if s.local() == "sldId" {
                    let id: u32 = s.attr("id").unwrap().parse().unwrap();
                    places.push(ids.iter().position(|x| *x == id).unwrap());
                }
            });
            out.push((e.attr("name").unwrap().to_owned(), places));
        }
    });
    out
}

#[test]
fn sections_hold_slides_that_stand_together_in_their_order() {
    let file = base();
    assert_eq!(
        sections(&file),
        [
            ("A".to_owned(), vec![0]),
            ("B".to_owned(), vec![1]),
            ("C".to_owned(), vec![2, 3, 4])
        ]
    );
    // The first slide goes behind the second, and a new one to the start.
    let (after, _) = run(
        &file,
        &edit(r#"{"slide": 1, "move_after": 2}, {"after": 0, "add": {"title": "New"}}"#),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    let found = sections(&after);
    // Every slide is in one section, and the sections follow each other.
    let all: Vec<usize> = found.iter().flat_map(|(_, s)| s.clone()).collect();
    assert_eq!(all, (0..6).collect::<Vec<_>>(), "{found:?}");
    assert_eq!(
        found.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        ["B", "A", "C"]
    );
    // A section whose slides are all gone stays, empty, where it stood.
    let (after, _) = run(&file, &edit(r#"{"slide": 2, "remove": true}"#)).unwrap();
    assert_eq!(
        sections(&after),
        [
            ("A".to_owned(), vec![0]),
            ("B".to_owned(), vec![]),
            ("C".to_owned(), vec![1, 2, 3])
        ]
    );
}

#[test]
fn nothing_leads_to_a_slide_that_is_gone() {
    // A button on the master that jumps to the second slide.
    let mut file = base();
    let rel = file.relate(MASTER, ns::rel::SLIDE, "/ppt/slides/slide2.xml");
    link_on_master(&mut file, &rel, "ppaction://hlinksldjump");
    sound(&file.write().unwrap());

    // As a template all slides go, and a new one takes the name of the
    // second: the button must not jump to it.
    let two =
        r#"{"kheru": 1, "template": "file.pptx", "slides": [{"title": "a"}, {"title": "b"}]}"#;
    let (after, _) = run(&file, two).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(after.contains("/ppt/slides/slide2.xml"));
    assert!(!text(&after, MASTER).contains("hlinkClick"));
    assert!(
        after
            .rels(MASTER)
            .unwrap()
            .by_type(ns::rel::SLIDE)
            .next()
            .is_none()
    );

    // Changed: the button stays while the slide is there, and goes with it.
    let (after, _) = run(&file, &edit(r#"{"slide": 1, "remove": true}"#)).unwrap();
    assert!(text(&after, MASTER).contains("hlinkClick"));
    let (after, _) = run(&file, &edit(r#"{"slide": 2, "remove": true}"#)).unwrap();
    assert!(!text(&after, MASTER).contains("hlinkClick"));
    // The link from the last slide to the second is gone as well; its
    // text stays.
    let last = text(&after, "/ppt/slides/slide5.xml");
    assert!(
        !last.contains("hlinkClick") && last.contains("two"),
        "{last}"
    );
}

#[test]
fn notes_another_slide_shows_are_not_removed_with_a_slide() {
    // The third slide claims the notes of the first as its own.
    let mut file = base();
    let notes = file
        .targets_by_type("/ppt/slides/slide1.xml", ns::rel::NOTES_SLIDE)
        .remove(0);
    file.relate("/ppt/slides/slide3.xml", ns::rel::NOTES_SLIDE, &notes);
    // And the fourth says the presentation itself is its notes.
    file.relate("/ppt/slides/slide4.xml", ns::rel::NOTES_SLIDE, PRESENTATION);
    let (after, _) = run(
        &file,
        &edit(r#"{"slide": 3, "remove": true}, {"slide": 4, "remove": true}"#),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    assert!(after.contains(&notes));
    assert!(text(&after, &notes).contains("Notes one"));

    // New notes for a slide do not write over anything but notes.
    let (after, _) = run(&file, &edit(r#"{"slide": 4, "notes": "Fresh"}"#)).unwrap();
    assert!(text(&after, PRESENTATION).contains("<p:sldIdLst>"));
    let fresh = after
        .targets_by_type("/ppt/slides/slide4.xml", ns::rel::NOTES_SLIDE)
        .remove(0);
    assert!(text(&after, &fresh).contains("Fresh"));
}

#[test]
fn the_properties_are_written_where_they_belong() {
    // The file says its presentation is where its properties are.
    let mut file = base();
    file.rels_mut(ROOT)
        .retain(|r| r.rel_type != ns::rel::CORE_PROPERTIES);
    file.relate(ROOT, ns::rel::CORE_PROPERTIES, PRESENTATION);
    let (after, _) = run(&file, AS_TEMPLATE).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(text(&after, PRESENTATION).contains("<p:sldIdLst>"));
    assert_eq!(
        after
            .rels(ROOT)
            .unwrap()
            .by_type(ns::rel::CORE_PROPERTIES)
            .count(),
        1
    );
}

#[test]
fn a_presentation_names_its_notes_master_once() {
    let count = |pkg: &Package| text(pkg, PRESENTATION).matches("<p:notesMasterId ").count();
    // The relationship is there, the entry in the presentation is not.
    let mut file = base();
    let pres = text(&file, PRESENTATION);
    let from = pres.find("<p:notesMasterIdLst>").unwrap();
    let to = pres.find("</p:notesMasterIdLst>").unwrap() + "</p:notesMasterIdLst>".len();
    let entry = pres[from..to].to_owned();
    patch(&mut file, PRESENTATION, &entry, "");
    for result in [
        run(&file, AS_TEMPLATE),
        run(&file, &edit(r#"{"slide": 3, "notes": "N"}"#)),
    ] {
        let (after, _) = result.unwrap_or_else(|p| panic!("{p:?}"));
        assert_eq!(count(&after), 1);
    }
    // The relationship leads to something that is no notes master.
    let mut file = base();
    file.rels_mut(PRESENTATION)
        .retain(|r| r.rel_type != ns::rel::NOTES_MASTER);
    patch(&mut file, PRESENTATION, &entry, "");
    file.relate(PRESENTATION, ns::rel::NOTES_MASTER, MASTER);
    let (after, _) = run(&file, AS_TEMPLATE).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(count(&after), 1);
    assert!(text(&after, MASTER).contains("<p:sldMaster"));
}

#[test]
fn the_same_picture_is_stored_once_however_often_it_is_put_in() {
    let file = base();
    let (after, _) = run(
        &file,
        &edit(
            r#"{"slide": 4, "pictures": {"Logo": {"src": "wide.png", "alt": "Wide"}}},
               {"slide": 4, "pictures": {"Logo": {"src": "wide.png", "alt": "A green bar"}}},
               {"add": {"title": "Again", "content": {"type": "picture", "src": "wide.png", "alt": "Once more"}}}"#,
        ),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    let media: Vec<&str> = after
        .names()
        .filter(|n| n.starts_with("/ppt/media/"))
        .collect();
    assert_eq!(media.len(), 1, "{media:?}");
    // The description is the new one.
    let slide = text(&after, "/ppt/slides/slide4.xml");
    assert!(slide.contains(r#"descr="A green bar""#) && !slide.contains("The logo"));
}

#[test]
fn a_new_picture_does_not_keep_the_old_description() {
    let file = base();
    let (after, warnings) = run(
        &file,
        &edit(r#"{"slide": 4, "pictures": {"Logo": "wide.png"}}"#),
    )
    .unwrap();
    assert!(!text(&after, "/ppt/slides/slide4.xml").contains("The logo"));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].path, "/changes/0/pictures/Logo");
    assert!(warnings[0].message.contains("description"));
}

#[test]
fn replacing_cannot_blow_a_file_up() {
    let file = base();
    // Thirty times "every a becomes two": a billion letters, if it were done.
    let doubling = vec![r#"{"replace": {"a": "aa"}}"#; 30].join(",");
    let started = std::time::Instant::now();
    let problems = run(&file, &edit(&doubling)).unwrap_err();
    assert!(started.elapsed().as_secs() < 30);
    assert!(
        problems
            .iter()
            .any(|p| p.path == "/changes" && p.message.contains("more")),
        "{problems:?}"
    );
    // A new text with a line end is not put into the middle of a line.
    let problems = run(
        &file,
        &edit(r#"{"slide": 2, "replace": {"first": "1\n2"}}"#),
    )
    .unwrap_err();
    assert_eq!(problems[0].path, "/changes/0/replace/first");
    // Line breaks without end in one text box.
    let breaks = "\\n".repeat(600);
    let problems = run(
        &file,
        &edit(&format!(r#"{{"slide": 2, "body": "{breaks}"}}"#)),
    )
    .unwrap_err();
    assert_eq!(problems[0].path, "/changes/0/body");
}

#[test]
fn texts_are_replaced_side_by_side() {
    let file = base();
    let (after, warnings) = run(
        &file,
        &edit(r#"{"slide": 2, "replace": {"first": "second", "second": "third"}}"#),
    )
    .unwrap();
    assert_eq!(warnings, Vec::new());
    let slide = text(&after, "/ppt/slides/slide2.xml");
    assert!(
        slide.contains("<a:t>second</a:t>") && slide.contains("<a:t>third</a:t>"),
        "{slide}"
    );
    assert!(!slide.contains("first"));
}

#[test]
fn a_slide_that_is_removed_is_not_changed_and_that_is_said() {
    let file = base();
    let (after, warnings) = run(
        &file,
        &edit(r#"{"slide": 2, "remove": true, "replace": {"nowhere": "x"}, "title": "T"}"#),
    )
    .unwrap();
    assert_eq!(slide_ids(&after).len(), 4);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].message.contains("removed"));
}

#[test]
fn a_slide_nothing_was_found_on_is_left_byte_for_byte() {
    let mut file = base();
    // A remark in the XML would be lost if the slide were written anew.
    patch(
        &mut file,
        "/ppt/slides/slide3.xml",
        "<p:cSld>",
        "<!-- kept --><p:cSld>",
    );
    let (after, _) = run(&file, &edit(r#"{"replace": {"aaa": "b"}}"#)).unwrap();
    assert!(text(&after, "/ppt/slides/slide3.xml").contains("<!-- kept -->"));
    assert!(text(&after, "/ppt/slides/slide2.xml").contains("Two b"));
}

#[test]
fn shapes_in_two_forms_are_found_and_both_changed() {
    let mut file = base();
    let slide = text(&file, "/ppt/slides/slide2.xml");
    // Wrap the body shape: a newer form and an older one beside it.
    let from = slide
        .find("<p:sp><p:nvSpPr><p:cNvPr id=\"3\"")
        .unwrap_or_else(|| {
            let at = slide.find("<p:sp>").unwrap();
            at + 1 + slide[at + 1..].find("<p:sp>").unwrap()
        });
    let to = from + slide[from..].find("</p:sp>").unwrap() + "</p:sp>".len();
    let shape = &slide[from..to];
    let name_at = shape.find("name=\"").unwrap() + 6;
    let name = &shape[name_at..name_at + shape[name_at..].find('"').unwrap()];
    let wrapped = format!(
        r#"<mc:AlternateContent xmlns:mc="{mc}"><mc:Choice Requires="a">{shape}</mc:Choice><mc:Fallback>{shape}</mc:Fallback></mc:AlternateContent>"#,
        mc = ns::MC
    );
    let name = name.to_owned();
    patch(&mut file, "/ppt/slides/slide2.xml", shape, &wrapped);
    let (after, warnings) = run(
        &file,
        &edit(&format!(r#"{{"slide": 2, "texts": {{"{name}": "Both"}}}}"#)),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(warnings, Vec::new());
    let slide = text(&after, "/ppt/slides/slide2.xml");
    assert_eq!(slide.matches("<a:t>Both</a:t>").count(), 2, "{slide}");
}

#[test]
fn a_file_with_numbers_far_apart_in_its_names_is_no_trap() {
    // Parts nothing lists, named so that looking for a free name by
    // doubling alone would never end.
    let mut file = base();
    let mut n: u64 = 8;
    while let Some(next) = n.checked_mul(2) {
        file.put(
            &format!("/ppt/slides/slide{n}.xml"),
            "application/xml",
            b"<x/>".to_vec(),
        )
        .unwrap();
        n = next;
    }
    for i in [6, 7] {
        file.put(
            &format!("/ppt/slides/slide{i}.xml"),
            "application/xml",
            b"<x/>".to_vec(),
        )
        .unwrap();
    }
    file.put(
        &format!("/ppt/slides/slide{}.xml", u64::MAX),
        "application/xml",
        b"<x/>".to_vec(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let (after, _) =
        run(&file, &edit(r#"{"add": {"title": "New"}}"#)).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(started.elapsed().as_secs() < 30);
    assert_eq!(slide_ids(&after).len(), 6);
}

#[test]
fn many_relationships_are_read_quickly() {
    let mut file = base();
    for i in 0..60_000 {
        file.rels_mut(MASTER)
            .add(HYPERLINK, &format!("https://example.com/{i}"), true);
    }
    let started = std::time::Instant::now();
    for result in both(&file) {
        result.unwrap_or_else(|p| panic!("{p:?}"));
    }
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}
