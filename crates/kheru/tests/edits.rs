//! Changing a presentation that exists: what the changes name is changed,
//! everything else stays as it is.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;

fn png(color: [u8; 4], w: u32, h: u32) -> Vec<u8> {
    kheru_ooxml::image::solid_png(w, h, color)
}

/// The file to change: five slides with notes, sections, a chart, a
/// picture, a table and a link from the last slide to the second.
fn original() -> Vec<u8> {
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png([200, 30, 30, 255], 4, 3));
    let json = r##"{"kheru": 1, "info": {"title": "Report 2025"}, "footer": {"text": "Acme 2025"}, "slides": [
        {"title": "Report 2025", "subtitle": "For the board", "notes": "Old notes", "section": "Start"},
        {"title": "Revenue 2025", "bullets": ["Revenue grew in 2025", "Costs fell"]},
        {"title": "Figures", "section": "Details", "chart": {"kind": "line", "series": [{"name": "s", "values": [1, 2]}]}},
        {"title": "Logo", "content": {"type": "picture", "src": "logo.png", "alt": "The logo", "name": "Logo"}},
        {"title": "Table", "content": [{"type": "table", "rows": [["Year", "2025"], ["Plan", "2026"]]},
                                        ["Back to ", {"type": "link", "to": "#2", "text": "revenue"}]]}
    ]}"##;
    render(json.as_bytes(), &assets, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn assets() -> Assets {
    let mut assets = Assets::new();
    assets.insert("report.pptx".into(), original());
    assets.insert("wide.png".into(), png([10, 200, 10, 255], 40, 10));
    assets
}

fn change(changes: &str) -> String {
    format!(r#"{{"kheru": 1, "edit": "report.pptx", "changes": [{changes}]}}"#)
}

fn done(changes: &str) -> (Package, Vec<Problem>) {
    let out = render(change(changes).as_bytes(), &assets(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    (sound(&out.pptx), out.warnings)
}

fn failed(json: &str) -> Vec<Problem> {
    let found = render(json.as_bytes(), &assets(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default();
    assert!(!found.is_empty(), "no error for {json}");
    // Checking finds the same as rendering.
    assert_eq!(
        check(json.as_bytes(), &assets(), &Limits::default())
            .unwrap_err()
            .problems,
        found
    );
    found
}

/// The parts of the slides in the order of the presentation.
fn slides(pkg: &Package) -> Vec<String> {
    let pres = pkg
        .xml("/ppt/presentation.xml", &kheru_ooxml::Limits::default())
        .unwrap();
    pres.child(ns::P, "sldIdLst")
        .unwrap()
        .elements()
        .map(|e| {
            pkg.target("/ppt/presentation.xml", e.attr_ns(ns::R, "id").unwrap())
                .unwrap()
        })
        .collect()
}

/// The first text of every slide, in order: its title.
fn titles(pkg: &Package) -> Vec<String> {
    slides(pkg)
        .iter()
        .map(|part| {
            let xml = text(pkg, part);
            let at = xml.find("<a:t>").unwrap() + 5;
            xml[at..at + xml[at..].find("</a:t>").unwrap()].to_owned()
        })
        .collect()
}

#[test]
fn nothing_but_what_is_named_changes() {
    let before = sound(&original());
    let (after, warnings) = done(r#"{"slide": 2, "replace": {"Costs fell": "Costs rose"}}"#);
    assert_eq!(warnings, Vec::new());
    let names = |p: &Package| p.names().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(names(&before), names(&after));
    for name in before.names() {
        if name == "/ppt/slides/slide2.xml" {
            assert!(text(&after, name).contains("Costs rose"));
            assert!(!text(&after, name).contains("Costs fell"));
            continue;
        }
        // The presentation is written anew, with the same content.
        if name == "/ppt/presentation.xml" {
            assert_eq!(slides(&before), slides(&after));
            continue;
        }
        assert_eq!(before.get(name), after.get(name), "{name}");
        assert_eq!(before.rels(name), after.rels(name), "{name}");
    }
    // The title of the file stays, too.
    assert!(text(&after, "/docProps/core.xml").contains("Report 2025"));

    // The same request gives the same file.
    let json = change(r#"{"slide": 2, "replace": {"Costs fell": "Costs rose"}}"#);
    let one = render(json.as_bytes(), &assets(), &Limits::default()).unwrap();
    let two = render(json.as_bytes(), &assets(), &Limits::default()).unwrap();
    assert_eq!(one.pptx, two.pptx);
    assert_eq!(one.slides, 5);
}

#[test]
fn text_is_replaced_on_one_slide_or_on_all() {
    let (after, warnings) = done(
        r#"{"replace": {"2025": "2026", "Report 2025": "Annual report 2026"}},
           {"slide": 5, "replace": {"Plan": "Target", "nowhere": "x"}}"#,
    );
    assert_eq!(titles(&after)[..2], ["Annual report 2026", "Revenue 2026"]);
    let table = text(&after, "/ppt/slides/slide5.xml");
    assert!(table.contains("<a:t>Target</a:t>") && !table.contains("2025"));
    // The footer of every slide was text of the slide too.
    assert!(text(&after, "/ppt/slides/slide3.xml").contains("Acme 2026"));
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].message.contains("properties of the file"));
    let hint = warnings[0].hint.as_deref().unwrap_or_default();
    assert!(hint.contains("Annual report 2026"), "{hint}");
    assert_eq!(warnings[1].path, "/changes/1/replace/nowhere");
    assert!(warnings[1].message.contains("on slide 5"));
}

#[test]
fn title_body_and_named_shapes_get_new_text() {
    let (after, warnings) = done(
        r#"{"slide": 1, "title": "New title", "subtitle": "Line one\nLine two"},
           {"slide": 2, "body": ["First", {"text": "Second", "level": 1}, "Third"]},
           {"slide": 4, "texts": {"Title 2": "Our logo"}, "hidden": true}"#,
    );
    assert_eq!(warnings, Vec::new());
    let one = text(&after, "/ppt/slides/slide1.xml");
    assert!(one.contains("<a:t>New title</a:t>") && !one.contains("Report 2025"));
    assert!(one.contains("<a:t>Line one</a:t></a:r><a:br"), "{one}");
    let two = text(&after, "/ppt/slides/slide2.xml");
    assert_eq!(
        two.matches("<a:t>").count(),
        4 + two.matches("Acme").count() + two.matches("<a:fld").count()
    );
    assert!(two.contains(r#"<a:pPr lvl="1"/>"#), "{two}");
    assert!(!two.contains("Costs fell"));
    let four = text(&after, "/ppt/slides/slide4.xml");
    assert!(four.contains("<a:t>Our logo</a:t>") && four.contains(r#"show="0""#));
    // Hidden slides can be shown again.
    let (again, _) = done(r#"{"slide": 4, "hidden": true}, {"slide": 4, "hidden": false}"#);
    assert!(!text(&again, "/ppt/slides/slide4.xml").contains("show="));
}

#[test]
fn new_text_is_in_the_language_the_request_names() {
    let json = r#"{"kheru": 1, "edit": "report.pptx", "lang": "fr-FR",
        "info": {"author": "Ada"},
        "changes": [{"slide": 1, "title": "Nouveau titre"},
                    {"slide": 2, "body": ["Premier", "Second"]},
                    {"slide": 4, "texts": {"Title 2": "Notre logo"}}]}"#;
    let out =
        render(json.as_bytes(), &assets(), &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    // The author signs comments, and there is none: the file keeps its own.
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert_eq!(out.warnings[0].path, "/info");
    let after = sound(&out.pptx);
    for (slide, words) in [
        (1, "Nouveau titre"),
        (2, "Premier"),
        (2, "Second"),
        (4, "Notre logo"),
    ] {
        let xml = text(&after, &format!("/ppt/slides/slide{slide}.xml"));
        assert!(
            xml.contains(&format!(r#"<a:r><a:rPr lang="fr-FR"/><a:t>{words}</a:t>"#)),
            "{words}: {xml}"
        );
    }
    // Text that was not changed keeps what it had, and without a language
    // in the request so does new text.
    let one = text(&after, "/ppt/slides/slide1.xml");
    assert!(one.contains("<a:r><a:t>For the board</a:t>"), "{one}");
    let (plain, _) = done(r#"{"slide": 1, "title": "New title"}"#);
    assert!(!text(&plain, "/ppt/slides/slide1.xml").contains("lang="));
}

#[test]
fn slides_are_removed_moved_and_added() {
    let (after, warnings) = done(
        r#"{"slide": 3, "remove": true},
           {"slide": 5, "move_after": 1},
           {"after": 0, "add": {"layout": "title", "title": "Cover"}},
           {"after": 2, "add": {"title": "Added", "bullets": ["x"], "notes": "Fresh notes"}},
           {"add": {"layout": "closing", "title": "The end"}}"#,
    );
    assert_eq!(warnings, Vec::new());
    assert_eq!(
        titles(&after),
        [
            "Cover",
            "Report 2025",
            "Table",
            "Revenue 2025",
            "Added",
            "Logo",
            "The end"
        ]
    );
    // The chart of the removed slide went with it; the picture stayed.
    assert_eq!(
        after
            .names()
            .filter(|n| n.starts_with("/ppt/charts/"))
            .count(),
        0
    );
    assert_eq!(
        after
            .names()
            .filter(|n| n.starts_with("/ppt/embeddings/"))
            .count(),
        0
    );
    assert_eq!(
        after
            .names()
            .filter(|n| n.starts_with("/ppt/media/"))
            .count(),
        1
    );
    assert!(!after.contains("/ppt/slides/slide3.xml"));
    // Old notes stay, new notes are there.
    let notes: String = after
        .names()
        .filter(|n| n.starts_with("/ppt/notesSlides/"))
        .map(|n| text(&after, n))
        .collect();
    assert!(notes.contains("Old notes") && notes.contains("Fresh notes"));
    // Every slide is in a section, and the sections follow the slides.
    let pres = text(&after, "/ppt/presentation.xml");
    assert_eq!(pres.matches("<p14:sldId ").count(), 7, "{pres}");
    assert_eq!(pres.matches("<p14:section ").count(), 2);
    // Slide identifiers are unique.
    let mut ids: Vec<&str> = pres
        .split("<p:sldId id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 7);
    // New slides use the layouts of the file.
    for part in slides(&after) {
        let layouts = after.targets_by_type(&part, ns::rel::SLIDE_LAYOUT);
        assert_eq!(layouts.len(), 1, "{part}");
    }
}

#[test]
fn links_to_a_removed_slide_are_taken_out() {
    let before = sound(&original());
    let last = text(&before, "/ppt/slides/slide5.xml");
    assert!(last.contains("hlinkClick"));
    let (after, _) = done(r#"{"slide": 2, "remove": true}"#);
    let last = text(&after, "/ppt/slides/slide5.xml");
    assert!(!last.contains("hlinkClick"), "{last}");
    assert!(last.contains("<a:t>revenue</a:t>"));
    // A link that still leads somewhere stays.
    let (after, _) = done(r#"{"slide": 3, "remove": true}"#);
    assert!(text(&after, "/ppt/slides/slide5.xml").contains("hlinkClick"));
}

#[test]
fn notes_take_the_place_of_the_old_ones() {
    let (after, warnings) = done(
        r#"{"slide": 1, "notes": "Better notes"}, {"slide": 2, "notes": ["First", "Second"]}"#,
    );
    assert_eq!(warnings, Vec::new());
    let of = |slide: &str| {
        let parts = after.targets_by_type(slide, ns::rel::NOTES_SLIDE);
        assert_eq!(parts.len(), 1, "{slide}");
        text(&after, &parts[0])
    };
    let one = of("/ppt/slides/slide1.xml");
    assert!(one.contains("Better notes") && !one.contains("Old notes"));
    assert!(of("/ppt/slides/slide2.xml").contains("Second"));
    assert_eq!(
        after
            .names()
            .filter(|n| n.starts_with("/ppt/notesSlides/"))
            .count(),
        2
    );
}

#[test]
fn a_picture_is_exchanged_and_keeps_its_place() {
    let before = sound(&original());
    let (after, warnings) =
        done(r#"{"slide": 4, "pictures": {"Logo": {"src": "wide.png", "alt": "A green bar"}}}"#);
    assert_eq!(warnings, Vec::new());
    let (old, new) = (
        text(&before, "/ppt/slides/slide4.xml"),
        text(&after, "/ppt/slides/slide4.xml"),
    );
    let frame = |xml: &str| {
        let at = xml.find("<p:pic>").unwrap();
        let from = at + xml[at..].find("<a:xfrm").unwrap();
        xml[from..from + xml[from..].find("</a:xfrm>").unwrap()].to_owned()
    };
    assert_eq!(frame(&old), frame(&new));
    // The new picture is wider than the frame: it is cut left and right.
    assert!(new.contains("<a:srcRect l=\""), "{new}");
    // The old picture is used by nothing any more and is gone.
    let media: Vec<&str> = after
        .names()
        .filter(|n| n.starts_with("/ppt/media/"))
        .collect();
    assert_eq!(media.len(), 1, "{media:?}");
    assert_eq!(
        after.get(media[0]).unwrap().data,
        png([10, 200, 10, 255], 40, 10)
    );
}

#[test]
fn what_cannot_be_done_is_said_with_its_place() {
    let at = |changes: &str| {
        let found = failed(&change(changes));
        (found[0].path.clone(), format!("{}", found[0]))
    };
    let (path, all) = at(r#"{"slide": 9, "title": "x"}"#);
    assert_eq!(path, "/changes/0/slide");
    assert!(all.contains("numbered 1 to 5"), "{all}");
    assert_eq!(at(r#"{"slide": 0, "title": "x"}"#).0, "/changes/0/slide");
    let (path, all) = at(r#"{"slide": 4, "texts": {"Lgo": "x"}}"#);
    assert_eq!(path, "/changes/0/texts/Lgo");
    assert!(all.contains("did you mean \"Logo\"?"), "{all}");
    let (path, all) = at(r#"{"slide": 4, "pictures": {"Title 2": "wide.png"}}"#);
    assert_eq!(path, "/changes/0/pictures/Title 2");
    assert!(all.contains("not a picture"), "{all}");
    assert_eq!(
        at(r#"{"slide": 4, "pictures": {"Logo": "none.png"}}"#).0,
        "/changes/0/pictures/Logo"
    );
    assert_eq!(
        at(r#"{"slide": 4, "subtitle": "x"}"#).0,
        "/changes/0/subtitle"
    );
    assert_eq!(at(r#"{"title": "x"}"#).0, "/changes/0");
    assert_eq!(at(r#"{"slide": 1, "add": {"title": "x"}}"#).0, "/changes/0");
    assert_eq!(at(r#"{"slide": 1, "after": 2}"#).0, "/changes/0/after");
    assert_eq!(
        at(r#"{"after": 6, "add": {"title": "x"}}"#).0,
        "/changes/0/after"
    );
    assert_eq!(
        at(r#"{"slide": 1, "move_after": 7}"#).0,
        "/changes/0/move_after"
    );
    assert_eq!(
        at(r#"{"slide": 1, "move_after": 3}, {"slide": 1, "move_after": 4}"#).0,
        "/changes/1/move_after"
    );
    assert_eq!(
        at(r#"{"slide": 1, "replace": {"": "x"}}"#).0,
        "/changes/0/replace/"
    );
    assert_eq!(at(r#"{"after": 1, "add": {"title": "x", "content": {"type": "picture", "src": "none.png"}}}"#).0, "/changes/0/add/content/src");
    let all: Vec<String> = (1..=5)
        .map(|n| format!(r#"{{"slide": {n}, "remove": true}}"#))
        .collect();
    assert_eq!(at(&all.join(",")).0, "/changes");

    let both = r#"{"kheru": 1, "edit": "report.pptx", "slides": [{"title": "x"}]}"#;
    assert_eq!(failed(both)[0].path, "/slides");
    let both = r#"{"kheru": 1, "edit": "report.pptx", "template": "report.pptx", "changes": []}"#;
    assert_eq!(failed(both)[0].path, "/template");
    let alone =
        r#"{"kheru": 1, "changes": [{"slide": 1, "title": "x"}], "slides": [{"title": "x"}]}"#;
    assert_eq!(failed(alone)[0].path, "/changes");
    let missing = r#"{"kheru": 1, "edit": "other.pptx", "changes": []}"#;
    assert_eq!(failed(missing)[0].path, "/edit");
    let mut junk = assets();
    junk.insert("report.pptx".into(), b"junk".to_vec());
    let err = render(change("").as_bytes(), &junk, &Limits::default()).unwrap_err();
    assert_eq!(err.problems[0].path, "/edit");
    assert!(err.problems[0].message.contains("the file"), "{err}");
}

#[test]
fn design_words_that_do_nothing_are_pointed_out() {
    let json = r#"{"kheru": 1, "edit": "report.pptx", "theme": "midnight", "info": {"title": "x"},
        "changes": [{"slide": 1}, {"after": 1, "add": {"title": "x", "section": "New"}}]}"#;
    let out = render(json.as_bytes(), &assets(), &Limits::default()).unwrap();
    let paths: Vec<&str> = out.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(paths, ["/theme", "/changes/0", "/changes/1/add/section"]);
}

#[test]
fn a_changed_file_can_be_changed_again() {
    let first = render(
        change(r#"{"slide": 3, "remove": true}, {"after": 1, "add": {"title": "Added"}}"#)
            .as_bytes(),
        &assets(),
        &Limits::default(),
    )
    .unwrap();
    let mut again = assets();
    again.insert("report.pptx".into(), first.pptx);
    let second = render(
        change(r#"{"slide": 2, "title": "Added and renamed"}, {"slide": 1, "move_after": 5}, {"add": {"title": "Last"}}"#)
            .as_bytes(),
        &again,
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&second.pptx);
    assert_eq!(
        titles(&pkg),
        [
            "Added and renamed",
            "Revenue 2025",
            "Logo",
            "Table",
            "Report 2025",
            "Last"
        ]
    );
}

#[test]
fn damaged_files_are_refused_or_changed_never_worse() {
    let good = sound(&original());
    let names: Vec<String> = good
        .names()
        .filter(|n| n.ends_with(".xml") || n.ends_with(".rels"))
        .map(str::to_owned)
        .collect();
    let json = change(
        r#"{"replace": {"2025": "2026"}},
           {"slide": 1, "title": "T", "notes": "N"},
           {"slide": 2, "body": ["a"], "remove": false},
           {"slide": 3, "remove": true},
           {"slide": 4, "pictures": {"Logo": "wide.png"}, "move_after": 0},
           {"after": 2, "add": {"title": "x", "bullets": ["y"]}}"#,
    );
    let swaps = [
        ("<p:sp>", "<p:grpSp>"),
        ("<a:p>", "<a:p><a:r/><a:r><a:t/></a:r>"),
        ("<p:txBody>", "<p:txBody><a:p/>"),
        ("<a:blip ", "<a:blip r:link=\"rId77\" "),
        ("<p:sldId ", "<p:sldId id=\"7\" "),
        ("<p14:sldId ", "<p14:sldId id=\"x\" "),
        ("name=\"", "name=\"\u{e9}"),
        ("<p:cSld>", "<p:cSld><p:spTree/>"),
        ("r:id=\"rId2\"", "r:id=\"rId1\""),
        ("<a:t>", "<a:t><a:t>x</a:t>"),
    ];
    let mut state = 0x1234_5678_9ABC_DEF1_u64;
    let mut rendered = 0;
    for round in 0..200 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let mut bad = good.clone();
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
        let mut assets = assets();
        assets.insert("report.pptx".into(), bad.write().unwrap());
        if let Ok(out) = render(json.as_bytes(), &assets, &Limits::default()) {
            // Whatever comes out holds together.
            sound(&out.pptx);
            rendered += 1;
        }
    }
    assert!(rendered > 0 && rendered < 200, "{rendered}");
}

/// Notes are not searched, so what stays there is told, once for each text.
#[test]
fn a_text_that_stays_in_the_notes_is_told() {
    let (_, warnings) = done(r#"{"replace": {"Old": "New", "2025": "2026"}}"#);
    let told: Vec<&Problem> = warnings
        .iter()
        .filter(|w| w.message.contains("stays in the speaker notes of slide 1"))
        .collect();
    assert_eq!(told.len(), 1, "{warnings:?}");
    assert_eq!(told[0].path, "/changes/0/replace/Old");
    // With new notes, on another slide or without the slide there is nothing to tell.
    for changes in [
        r#"{"replace": {"Old": "New"}}, {"slide": 1, "notes": "Fresh"}"#,
        r#"{"slide": 2, "replace": {"Old": "New"}}"#,
        r#"{"replace": {"Old": "New"}}, {"slide": 1, "remove": true}"#,
    ] {
        let (_, warnings) = done(changes);
        assert!(
            warnings
                .iter()
                .all(|w| !w.message.contains("speaker notes")),
            "{changes}: {warnings:?}"
        );
    }
}
