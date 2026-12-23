//! What showed when slides were made for real work: grey text that another
//! program cut, footers that new slides lacked, rows with missing cells,
//! Markdown in texts, and small diagrams.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, render};
use kheru_ooxml::image::solid_png;
use kheru_ooxml::ns;
use kheru_ooxml::opc::Package;
use kheru_ooxml::xml::Element;
use serde_json::{Value, json};

fn made_with(doc: &Value, assets: &Assets) -> (Output, Package) {
    let mut doc = doc.clone();
    doc["kheru"] = json!(1);
    let out = render(doc.to_string().as_bytes(), assets, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    (out, pkg)
}

fn made(doc: &Value) -> (Output, Package) {
    made_with(doc, &Assets::new())
}

/// Changes a presentation.
fn changed(pptx: &[u8], changes: &Value) -> (Output, Package) {
    let mut assets = Assets::new();
    assets.insert("a.pptx".into(), pptx.to_vec());
    made_with(&json!({"edit": "a.pptx", "changes": changes}), &assets)
}

/// Counts the see-through colours of letters and markers below an element.
fn see_through(e: &Element, in_text: bool) -> usize {
    let letters = ["rPr", "defRPr", "endParaRPr", "buClr"].contains(&e.local());
    // The shadow and the outline of letters are no letters.
    let other = ["effectLst", "ln", "highlight"].contains(&e.local());
    let here = (in_text || letters) && !other;
    usize::from(here && e.is(ns::A, "alpha"))
        + e.elements().map(|c| see_through(c, here)).sum::<usize>()
}

fn see_through_in(pkg: &Package) -> Vec<String> {
    let limits = kheru_ooxml::Limits::default();
    pkg.names()
        .filter(|n| n.ends_with(".xml") && n.starts_with("/ppt/"))
        .filter(|n| see_through(&pkg.xml(n, &limits).unwrap(), false) > 0)
        .map(str::to_owned)
        .collect()
}

fn full_deck() -> Value {
    json!([
        {"layout": "title", "title": "A title", "subtitle": "Below it"},
        {"layout": "section", "title": "A section", "subtitle": "Below it"},
        {"title": "Text", "bullets": ["One", {"type": "list", "items": ["Two"]}], "source": "Source: us"},
        {"title": "Steps", "timeline": [{"title": "Jan", "text": "Go"}, {"title": "Feb", "text": "On", "state": "active"}]},
        {"title": "Chart", "chart": {"kind": "column", "categories": ["a"], "series": [{"name": "N", "values": [3]}]}},
        {"title": "People", "team": [{"name": "Mia", "role": "Lead", "text": "Knows"}]},
        {"title": "Said", "quote": {"text": "Yes", "name": "Jon", "role": "Chef"}},
        {"title": "Cards", "content": {"type": "cards", "items": [{"title": "A", "text": "b"}, {"title": "C", "text": "d"}]}},
        {"title": "Code", "code": {"text": "let a = 1;", "line_numbers": true}},
        {"title": "Table", "table": {"rows": [[{"type": "span", "text": "soft", "color": "muted"}, "b"]]}},
        {"title": "Dark", "tone": "dark", "bullets": [{"type": "span", "text": "soft", "color": "muted"}], "source": "Source: us"},
        {"layout": "closing", "title": "Thanks", "subtitle": "Questions?"}
    ])
}

/// LibreOffice cuts see-through letters off at the bottom.
#[test]
fn letters_are_solid() {
    for theme in kheru::design::THEMES {
        let (out, pkg) = made(&json!({"theme": theme,
            "footer": {"text": "Foot", "date": "May"}, "slides": full_deck()}));
        assert_eq!(see_through_in(&pkg), Vec::<String>::new(), "{theme}");
        assert!(
            !out.warnings.iter().any(|w| w.message.contains("contrast")),
            "{theme}: {:?}",
            out.warnings
        );
        // Into a file of ours, too.
        let (_, pkg) = changed(
            &out.pptx,
            &json!([{"add": {"title": "New", "bullets": ["a"], "source": "Source: us"}},
                    {"add": {"title": "New", "tone": "dark", "timeline": [{"title": "Jan", "text": "Go"}]}}]),
        );
        assert_eq!(see_through_in(&pkg), Vec::<String>::new(), "{theme}");
    }
}

#[test]
fn grey_is_what_it_looked_like() {
    let (_, pkg) = made(
        &json!({"theme": "paper", "footer": {"text": "Foot"}, "slides": [
        {"title": "T", "bullets": ["a"]}, {"title": "T", "bullets": ["a"], "background": "#FFE0E0"}]}),
    );
    let design = |name: &str| text(&pkg, name);
    // The footer of an ordinary slide takes its grey from the layout.
    let slide = design("/ppt/slides/slide1.xml");
    let foot = |xml: &str| {
        let from = xml.find("type=\"ftr\"").expect("a footer");
        xml[from..].split("</p:sp>").next().unwrap().to_owned()
    };
    assert!(!foot(&slide).contains("<a:solidFill>"), "{slide}");
    let master = foot(&design("/ppt/slideMasters/slideMaster1.xml"));
    assert!(master.contains("<a:srgbClr val=\""), "{master}");
    // On another colour it is mixed with that one.
    assert!(
        foot(&design("/ppt/slides/slide2.xml")).contains("<a:srgbClr val=\""),
        "{slide}"
    );
}

#[test]
fn what_is_meant_to_shine_through_does() {
    let mark =
        json!({"type": "span", "text": "DRAFT", "color": {"base": "#808080", "opacity": 0.2}});
    let (_, pkg) = made(
        &json!({"slides": [{"title": "T", "bullets": ["a"], "elements": [
        {"type": "text", "content": [[mark]], "x": 100, "y": 200, "width": 600, "height": 100}]}]}),
    );
    assert_eq!(see_through_in(&pkg), vec!["/ppt/slides/slide1.xml"]);
}

#[test]
fn letters_on_a_photo_are_solid_and_can_be_read() {
    let mut assets = Assets::new();
    assets.insert("dark.png".into(), solid_png(64, 36, [10, 14, 30, 255]));
    let (out, pkg) = made_with(
        &json!({"footer": {"text": "Foot"}, "slides": [{"title": "T", "layout": "title_only",
            "background_picture": "dark.png", "footer": true, "source": "Source: us",
            "timeline": [{"title": "Jan", "text": "Go"}]}]}),
        &assets,
    );
    assert_eq!(see_through_in(&pkg), Vec::<String>::new());
    assert!(
        !out.warnings.iter().any(|w| w.message.contains("contrast")),
        "{:?}",
        out.warnings
    );
}

/// The slides of a file in their order, as text.
fn slides(pkg: &Package) -> Vec<String> {
    let limits = kheru_ooxml::Limits::default();
    let whole = pkg.xml("/ppt/presentation.xml", &limits).unwrap();
    whole
        .child(ns::P, "sldIdLst")
        .unwrap()
        .elements()
        .map(|e| {
            let id = e.attr_ns(ns::R, "id").unwrap();
            text(pkg, &pkg.target("/ppt/presentation.xml", id).unwrap())
        })
        .collect()
}

fn has(slide: &str, kind: &str) -> bool {
    slide.contains(&format!("type=\"{kind}\""))
}

#[test]
fn an_added_slide_has_the_footer_of_the_others() {
    let old = made(
        &json!({"footer": {"text": "Müller & Söhne 2025", "date": "May 2025"}, "slides": [
        {"layout": "title", "title": "Start"}, {"title": "One", "bullets": ["a"]},
        {"layout": "closing", "title": "End"}]}),
    )
    .0
    .pptx;
    let new = json!({"title": "New", "bullets": ["b"]});
    for after in [0, 1, 2, 3] {
        let (_, pkg) = changed(&old, &json!([{"after": after, "add": new}]));
        let slide = &slides(&pkg)[after];
        assert!(slide.contains("Müller &amp; Söhne 2025"), "{after} {slide}");
        assert!(slide.contains("May 2025") && has(slide, "sldNum"));
    }
    // What is replaced everywhere is new there as well.
    let (_, pkg) = changed(
        &old,
        &json!([{"replace": {"2025": "2026"}}, {"after": 2, "add": new}]),
    );
    let slide = &slides(&pkg)[2];
    assert!(slide.contains("Söhne 2026") && slide.contains("May 2026"));
    assert!(!slide.contains("2025"));
}

#[test]
fn the_document_decides_on_the_footer() {
    let old = made(
        &json!({"footer": {"text": "Old foot", "number": false}, "slides": [
        {"title": "One", "bullets": ["a"]}]}),
    )
    .0
    .pptx;
    let with = |footer: Value| {
        let mut assets = Assets::new();
        assets.insert("a.pptx".into(), old.clone());
        let mut doc =
            json!({"edit": "a.pptx", "changes": [{"add": {"title": "New", "bullets": ["b"]}}]});
        if !footer.is_null() {
            doc["footer"] = footer;
        }
        slides(&made_with(&doc, &assets).1)[1].clone()
    };
    // The others have no number, so it has none.
    let slide = with(Value::Null);
    assert!(slide.contains("Old foot") && !has(&slide, "sldNum"));
    let slide = with(json!({"number": true}));
    assert!(slide.contains("Old foot") && has(&slide, "sldNum"));
    let slide = with(json!({"text": "New foot"}));
    assert!(slide.contains("New foot") && !slide.contains("Old foot"));
    let slide = with(json!({"text": ""}));
    assert!(!has(&slide, "ftr"));
}

/// A date PowerPoint keeps up to date stays one.
#[test]
fn a_date_that_is_a_field_stays_one() {
    let old = made(&json!({"footer": {"date": "1.2.2026"}, "slides": [
        {"title": "One", "bullets": ["a"]}]}))
    .0
    .pptx;
    let limits = kheru_ooxml::Limits::default();
    let mut pkg = Package::read(&old, &limits).unwrap();
    let name = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(pkg.get(name).unwrap().data.to_vec()).unwrap();
    let at = xml.find("type=\"dt\"").unwrap();
    let from = at + xml[at..].find("<a:r>").unwrap();
    let to = from + xml[from..].find("</a:r>").unwrap() + "</a:r>".len();
    let field = "<a:fld id=\"{5BCAD085-E8A6-8845-BD4E-CB4CCA059FC4}\" type=\"datetime1\"><a:rPr/><a:t>1.2.2026</a:t></a:fld>";
    let xml = format!("{}{field}{}", &xml[..from], &xml[to..]);
    let kind = pkg.get(name).unwrap().content_type.clone();
    pkg.put_xml(name, &kind, xml).unwrap();
    let old = pkg.write().unwrap();
    let (_, pkg) = changed(&old, &json!([{"add": {"title": "New", "bullets": ["b"]}}]));
    let slide = &slides(&pkg)[1];
    assert!(
        slide.contains("type=\"datetime1\"") && slide.contains("1.2.2026"),
        "{slide}"
    );
}

/// Words around a field, and a number among the words.
#[test]
fn a_footer_keeps_all_it_says() {
    let old = made(
        &json!({"footer": {"text": "FOOT", "date": "DATE", "number": false}, "slides": [
        {"title": "One", "bullets": ["a"]}, {"title": "Two", "bullets": ["a"]}]}),
    )
    .0
    .pptx;
    let mut pkg = Package::read(&old, &kheru_ooxml::Limits::default()).unwrap();
    let id = "id=\"{5BCAD085-E8A6-8845-BD4E-CB4CCA059FC4}\"";
    for name in ["/ppt/slides/slide1.xml", "/ppt/slides/slide2.xml"] {
        let xml = String::from_utf8(pkg.get(name).unwrap().data.to_vec()).unwrap();
        let day = format!(
            "</a:t></a:r><a:fld {id} type=\"datetime1\"><a:rPr/><a:t>1.2.2026</a:t></a:fld>"
        );
        let number = format!("<a:fld {id} type=\"slidenum\"><a:rPr/><a:t>1</a:t></a:fld>");
        let xml = xml
            .replace(
                "FOOT</a:t></a:r>",
                &format!("**ACME** 2025, {day}<a:r><a:t>, page </a:t></a:r>{number}"),
            )
            .replace("DATE</a:t></a:r>", &format!("Berlin, {day}"));
        let kind = pkg.get(name).unwrap().content_type.clone();
        pkg.put_xml(name, &kind, xml).unwrap();
    }
    let old = pkg.write().unwrap();
    let (out, pkg) = changed(
        &old,
        &json!([
        {"slide": 1, "replace": {"2025": "2026"}}, {"slide": 2, "replace": {"2025": "2027"}},
        {"after": 1, "add": {"title": "New", "bullets": ["b"]}}]),
    );
    let slide = &slides(&pkg)[1];
    assert!(slide.contains("**ACME** 2026, 1.2.2026, page "), "{slide}");
    assert!(slide.contains("type=\"slidenum\""), "{slide}");
    assert!(slide.contains("Berlin, 1.2.2026"), "{slide}");
    // The author of the change did not write the stars.
    assert!(!out.warnings.iter().any(|w| w.message.contains("Markdown")));
}

#[test]
fn a_footer_is_told_of_once() {
    let page = json!({"title": "T", "bullets": ["a"]});
    let found = warned(&json!({"footer": {"text": "**Secret**"}, "slides": [page, page, page]}));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].0.starts_with("/footer"));
}

/// A file of ours holds fixed greys; on a dark slide they are soft as well.
#[test]
fn greys_of_a_file_are_soft_on_a_dark_slide() {
    let old =
        made(&json!({"footer": {"text": "Foot"}, "slides": [{"title": "One", "bullets": ["a"]}]}))
            .0
            .pptx;
    let dark = json!([{"layout": "title", "tone": "dark", "title": "T", "subtitle": "Below"}]);
    let mut assets = Assets::new();
    assets.insert("a.pptx".into(), old);
    let (_, from_file) = made_with(&json!({"template": "a.pptx", "slides": dark}), &assets);
    let (_, own) = made(&json!({"slides": dark}));
    let grey = |pkg: &Package| {
        let xml = text(pkg, "/ppt/slides/slide1.xml");
        let to = xml.find("Below").unwrap();
        let from = xml[..to].rfind("srgbClr val=\"").expect("a fixed grey") + 13;
        xml[from..from + 6].to_owned()
    };
    assert_eq!(grey(&from_file), grey(&own));
}

/// More text in a diagram is no reason to leave the place it has.
#[test]
fn a_diagram_drawn_anew_stays_in_its_room() {
    let (old, _) = made(
        &json!({"slides": [{"title": "T", "diagram": "flowchart LR\n A[Ask] --> B[Answer]"}]}),
    );
    let (_, pkg) = changed(
        &old.pptx,
        &json!([{"slide": 1, "diagrams": {"Diagram 3": {"source":
        "flowchart LR\n A[Ask the customer] --> B[Answer in detail] --> C[Close the case] --> D[File it] --> E[Report]"}}}]),
    );
    let slide = &slides(&pkg)[0];
    let at = &slide[slide.find("name=\"Diagram").unwrap()..];
    let number = |key: &str| -> f64 {
        let from = at.find(key).unwrap() + key.len();
        at[from..]
            .split('"')
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
            / 12700.0
    };
    let (x, w) = (number("<a:off x=\""), number("<a:ext cx=\""));
    assert!(x >= 53.0 && x + w <= 907.0, "{x} {w}");
}

fn warned(doc: &Value) -> Vec<(String, String)> {
    let warnings = made(doc).0.warnings;
    warnings.into_iter().map(|w| (w.path, w.message)).collect()
}

#[test]
fn rows_with_missing_cells_are_told() {
    let found = warned(&json!({"slides": [{"title": "T", "table": {
        "header": [["a", "b", "c"]],
        "rows": [["1", "2", "3"], ["1"], [{"type": "cell", "content": "x", "rowspan": 2}, "2", "3"],
                 ["2", "3"], [{"type": "cell", "content": "x", "colspan": 3}], ["1", "2"]],
        "footer": [["Sum", "", "9"]]}}]}));
    let paths: Vec<&str> = found.iter().map(|w| w.0.as_str()).collect();
    assert_eq!(
        paths,
        ["/slides/0/table/rows/1", "/slides/0/table/rows/5"],
        "{found:?}"
    );
    assert!(found[0].1.contains("1 of the 3 columns"), "{found:?}");
}

#[test]
fn markdown_is_told_once_at_its_place() {
    let found = warned(&json!({"slides": [
        {"title": "The **new** plant", "bullets": ["fine", "**Fett** hier"], "notes": "Say `this`",
         "table": {"header": [["a", "b"]], "rows": [["**1**", "2 * 3 * 4"]]}},
        {"title": "Code is code", "code": "a = '**b**'"},
        {"title": "So is this", "bullets": [["Call ", {"type": "code", "text": "**kwargs**"}]]}]}));
    let mut paths: Vec<&str> = found.iter().map(|w| w.0.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "/slides/0/bullets/1",
            "/slides/0/notes",
            "/slides/0/table/rows/0/0",
            "/slides/0/title"
        ],
        "{found:?}"
    );
    assert!(found.iter().all(|w| w.1.contains("Markdown")));
    // Changes put text on slides as well.
    let old = made(&json!({"slides": [{"title": "T", "bullets": ["a"]}]}))
        .0
        .pptx;
    let (out, _) = changed(&old, &json!([{"slide": 1, "body": ["**b**"]}]));
    assert_eq!(out.warnings[0].path, "/changes/0/body");
    assert!(out.warnings[0].message.contains("Markdown"));
}

/// The largest letters of a slide below its title, in points.
fn letters(slide: &str) -> f64 {
    let from = slide.find("name=\"Diagram").expect("a diagram");
    slide[from..]
        .split(" sz=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next()?.parse::<f64>().ok())
        .fold(0.0, f64::max)
        / 100.0
}

#[test]
fn a_diagram_uses_the_room_there_is() {
    let small = "flowchart LR\n A[Ask] --> B[Answer]";
    let of = |slide: Value| {
        let (out, pkg) = made(&json!({"slides": [slide]}));
        (letters(&slides(&pkg)[0]), out)
    };
    let (alone, old) = of(json!({"title": "T", "diagram": small}));
    assert_eq!(alone, 24.0);
    // Text that needs the room keeps it.
    let text: Vec<Value> = (0..9).map(|i| json!(format!("Point {i}"))).collect();
    let (beside, _) = of(json!({"title": "T", "content": [
        {"type": "list", "items": text}, {"type": "diagram", "source": small}]}));
    assert!(beside < 24.0, "{beside}");
    // A place given by hand is filled.
    let (placed, _) = of(json!({"title": "T", "elements": [
        {"type": "diagram", "source": small, "x": 60, "y": 130, "width": 840, "height": 340}]}));
    assert_eq!(placed, 24.0);
    // Drawn anew its letters are as large as before.
    let (_, pkg) = changed(
        &old.pptx,
        &json!([{"slide": 1, "diagrams": {"Diagram 3": {"source": "flowchart LR\n A[Ask] --> C[Wait]"}}}]),
    );
    let slide = &slides(&pkg)[0];
    assert!(slide.contains("Wait"));
    assert!(letters(slide) >= 23.0, "{}", letters(slide));
}

/// What programs show that do not know formulas.
fn older_form(pkg: &Package) -> String {
    let slide = &slides(pkg)[0];
    let (_, old) = slide.split_once("<mc:Fallback>").unwrap();
    old.split_once("</mc:Fallback>").unwrap().0.to_owned()
}

#[test]
fn a_formula_stands_in_short_signs_where_formulas_are_not_known() {
    let spoken = "The standard error is the standard deviation divided by the square root of the number of samples";
    let (_, pkg) = made(
        &json!({"kheru": 1, "slides": [{"title": "Error", "content": [
            {"type": "equation", "tex": "SE = \\frac{s}{\\sqrt{n}}", "alt": spoken},
            "One point", "Another point"
        ]}]}),
    );
    let old = older_form(&pkg);
    assert!(old.contains("<a:t>SE = s/√n</a:t>"), "{old}");
    // The words are still there for those who cannot see it.
    assert!(old.contains(&format!(r#"descr="{spoken}""#)));
    assert!(!old.contains(&format!("<a:t>{spoken}")));

    // Small digits, and in a line of text too.
    let (_, pkg) = made(&json!({"kheru": 1, "slides": [{"title": "T", "content": [
        ["It holds ", {"type": "math", "tex": "x_1^2 + y^{n-1} = z_{ij}", "alt": "some words"}, "."]
    ]}]}));
    let old = older_form(&pkg);
    assert!(old.contains("x₁² + yⁿ⁻¹ = z_(ij)"), "{old}");

    // Numbers of several digits stay one number.
    let (_, pkg) =
        made(&json!({"slides": [{"title": "T", "equation": "2^{10} x_{12} 3 + \\log_{10} y"}]}));
    let old = older_form(&pkg);
    assert!(old.contains("2¹⁰ x₁₂ 3 + log₁₀ y"), "{old}");

    // Lines stay lines, and what stands below a large sign stays with it.
    let (_, pkg) = made(&json!({"slides": [{"title": "T",
        "equation": "a &= b^2 \\\\ c &= \\sum_{i=1}^{n} e^{-x^2}"}]}));
    let old = older_form(&pkg);
    assert!(
        old.contains("<a:t>a = b²</a:t>") && old.contains("<a:br"),
        "{old}"
    );
    assert!(old.contains("∑_(i = 1)^n e^(−x²)"), "{old}");

    // A long one gets smaller until it fits, and a short one does not.
    let size = |tex: &str| -> u32 {
        let (_, pkg) = made(&json!({"kheru": 1, "slides": [{"title": "T", "elements": [
            {"type": "equation", "tex": tex, "x": 60, "y": 200, "width": 400, "height": 60, "size": 28}
        ]}]}));
        let old = older_form(&pkg);
        let (_, rest) = old.split_once(r#" sz=""#).unwrap();
        rest.split_once('"').unwrap().0.parse().unwrap()
    };
    assert_eq!(size("a = b"), 2800);
    let long = size(
        r"\frac{\frac{a+b+c+d}{e+f+g+h}}{\frac{i+j+k+l}{m+n+o+p}} = \frac{\frac{a+b+c+d}{e+f+g+h}}{\frac{i+j+k+l}{m+n+o+p}}",
    );
    assert!((1000..2800).contains(&long), "{long}");
}

/// The properties of a file as XML.
fn core(pkg: &Package) -> String {
    text(pkg, "/docProps/core.xml")
}

#[test]
fn the_title_in_the_properties_can_be_changed() {
    let deck = json!({"kheru": 1, "info": {"title": "Report 2025", "author": "Ada", "subject": "Sales 2025"},
        "slides": [{"title": "Report 2025"}, {"title": "Two"}]});
    let (out, _) = made(&deck);
    let edit = |info: Value, changes: Value| {
        let mut assets = Assets::new();
        assets.insert("a.pptx".into(), out.pptx.clone());
        let doc = json!({"kheru": 1, "edit": "a.pptx", "info": info, "changes": changes});
        made_with(&doc, &assets)
    };
    // It is told what still holds the old text, and how to change it.
    let year = json!([{"replace": {"2025": "2026"}}]);
    let (told, pkg) = edit(json!({}), year.clone());
    assert!(core(&pkg).contains("<dc:title>Report 2025</dc:title>"));
    let said: Vec<String> = told.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].contains("the title in the properties of the file still says \"Report 2025\"")
            && said[0].contains(r#"{"info":{"title":"Report 2026"}}"#),
        "{said:?}"
    );
    // The advice works, and the rest stays.
    let (told, pkg) = edit(
        json!({"title": "Report 2026", "subject": "Sales 2026"}),
        year,
    );
    assert_eq!(told.warnings, Vec::new());
    let xml = core(&pkg);
    assert!(
        xml.contains("<dc:title>Report 2026</dc:title>")
            && xml.contains("<dc:subject>Sales 2026</dc:subject>")
            && xml.contains("<dc:creator>Ada</dc:creator>")
            && !xml.contains("2025"),
        "{xml}"
    );
    // Letters within a word are no reason to say so.
    let (told, _) = edit(json!({}), json!([{"slide": 2, "replace": {"o": "0"}}]));
    assert_eq!(told.warnings, Vec::new());
    let (told, _) = edit(
        json!({"author": "Eve"}),
        json!([{"slide": 2, "title": "2"}]),
    );
    assert_eq!(told.warnings.len(), 1, "{:?}", told.warnings);
    // An empty one is taken out; the author is not changed, which is told.
    let (told, pkg) = edit(
        json!({"title": "", "author": "Eve"}),
        json!([{"slide": 2, "title": "2"}]),
    );
    assert!(!core(&pkg).contains("dc:title") && core(&pkg).contains("Ada"));
    assert_eq!(told.warnings.len(), 1, "{:?}", told.warnings);
    assert_eq!(told.warnings[0].path, "/info");
    // Who asks what a file holds learns of it.
    let held = kheru::inspect(&out.pptx, &Limits::default()).unwrap();
    assert_eq!(held["info"]["title"], "Report 2025");

    // A file without such properties gets them, one with odd prefixes keeps them.
    let mut bare = sound(&out.pptx);
    bare.remove("/docProps/core.xml");
    bare.rels_mut("/")
        .retain(|r| !r.target.contains("core.xml"));
    let mut odd = sound(&out.pptx);
    odd.put_xml(
        "/docProps/core.xml",
        "application/vnd.openxmlformats-package.core-properties+xml",
        r#"<coreProperties xmlns="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"><title xmlns="http://purl.org/dc/elements/1.1/">Old</title><revision>3</revision></coreProperties>"#.into(),
    )
    .unwrap();
    for (file, kept) in [(bare, ""), (odd, "<revision>3</revision>")] {
        let mut assets = Assets::new();
        assets.insert("a.pptx".into(), file.write().unwrap());
        let doc = json!({"kheru": 1, "edit": "a.pptx", "info": {"title": "A & B", "keywords": ["x", "y"]},
            "changes": [{"slide": 2, "title": "2"}]});
        let (out, pkg) = made_with(&doc, &assets);
        let held = kheru::inspect(&out.pptx, &Limits::default()).unwrap();
        assert_eq!(held["info"], json!({"title": "A & B", "keywords": "x, y"}));
        let name = pkg.targets_by_type("/", ns::rel::CORE_PROPERTIES);
        let xml = text(&pkg, &name[0]);
        assert!(xml.contains(kept) && !xml.contains("Old"), "{xml}");
    }
}

#[test]
fn a_pie_keeps_to_shades_of_one_colour() {
    let pie = |kind: &str, theme: &str, count: usize, colors: Value| {
        let names: Vec<String> = (0..count).map(|i| format!("Part {i}")).collect();
        let values: Vec<usize> = (1..=count).rev().collect();
        let mut chart = json!({"kind": kind, "categories": names, "series": [{"values": values}]});
        if !colors.is_null() {
            chart["colors"] = colors;
        }
        let (_, pkg) =
            made(&json!({"kheru": 1, "theme": theme, "slides": [{"title": "T", "chart": chart}]}));
        let xml = text(&pkg, "/ppt/charts/chart1.xml");
        let points = xml.split("<c:dPt>").skip(1);
        points
            .map(|p| p.split_once("<a:solidFill>").unwrap().1)
            .map(|p| p.split_once("</a:solidFill>").unwrap().0.to_owned())
            .collect::<Vec<String>>()
    };
    for theme in ["kheru", "midnight", "paper", "slate", "forest", "ember"] {
        for kind in ["pie", "doughnut"] {
            for count in [1, 2, 3, 4, 6] {
                let fills = pie(kind, theme, count, Value::Null);
                assert_eq!(fills.len(), count);
                assert!(
                    fills.iter().all(|f| f.contains(r#"val="accent1""#)),
                    "{fills:?}"
                );
                let mut each = fills.clone();
                each.dedup();
                assert_eq!(each.len(), count, "{theme} {fills:?}");
            }
        }
    }
    let many = pie("pie", "kheru", 8, Value::Null);
    let first = many
        .iter()
        .filter(|f| f.contains(r#"val="accent1""#))
        .count();
    assert_eq!((many.len(), first), (8, 4));
    // Odd themes: slices that touch never look the same.
    for accent in [
        "#FFD400", "#FFFFFF", "#E8F0FF", "#FFC000", "#000000", "#101840", "#808080", "#7F0000",
    ] {
        for base in ["kheru", "midnight", "slate"] {
            for count in [2, 3, 4, 6, 7, 8, 12, 13, 19, 25] {
                let theme = json!({"base": base, "colors": {"accent1": accent}});
                let parts: Vec<String> = (0..count).map(|i| i.to_string()).collect();
                let laid = kheru::lay_out(
                    json!({"kheru": 1, "theme": theme, "slides": [{"title": "T", "chart": {"kind": "pie", "categories": parts,
                        "series": [{"values": vec![1; count]}]}}]}).to_string().as_bytes(),
                    &Assets::new(),
                    &Limits::default(),
                )
                .unwrap_or_else(|f| panic!("{f}"));
                let colors = laid.design.slices(count);
                let at = |i: usize| laid.design.rgb(&colors[i % colors.len()]);
                for i in 0..count {
                    let (a, b) = (at(i), at((i + 1) % count));
                    let far: u32 = (0..3).map(|k| u32::from(a[k].abs_diff(b[k]))).sum();
                    assert!(far >= 18, "{accent} on {base}, {i} of {count}: {a:?} {b:?}");
                }
            }
        }
    }
    // What is picked out has the accent colour, unless that is everything.
    // It stands at the series and at each slice that has it.
    let picked = |accent: &str, names: Value| {
        let (_, pkg) = made(
            &json!({"theme": {"base": "kheru", "colors": {"accent1": accent}}, "slides": [{"title": "T",
            "chart": {"kind": "pie", "categories": ["a", "b", "c"], "highlight": names, "series": [{"values": [3, 2, 1]}]}}]}),
        );
        let xml = text(&pkg, "/ppt/charts/chart1.xml");
        ["accent1\"/>", "accent2\"/>"].map(|c| xml.matches(c).count())
    };
    assert_eq!(picked("#2563EB", json!("c")), [2, 0]);
    assert_eq!(picked("#FFFFFF", json!("c")), [0, 2]);
    assert_eq!(picked("#2563EB", json!(["a", "b", "c"])), [2, 0]);
    // Who names colours gets them.
    let own = pie("pie", "kheru", 2, json!(["#AA0000", "accent2"]));
    assert!(
        own[0].contains("AA0000") && own[1].contains("accent2"),
        "{own:?}"
    );
}

#[test]
fn usual_spellings_are_taken_and_told() {
    let doc = json!({"slides": [
        {"heading": "One", "chart": {"type": "donut", "categories": ["a", "b"], "series": [{"label": "S", "data": [1, 2]}]}},
        {"title": "Two", "bulletPoints": ["x"]},
    ]});
    let (out, pkg) = made(&doc);
    assert!(text(&pkg, "/ppt/charts/chart1.xml").contains("<c:doughnutChart>"));
    let told: Vec<(String, String)> = out
        .warnings
        .iter()
        .map(|w| (w.path.clone(), w.message.clone()))
        .collect();
    for (path, message) in [
        ("/slides/0/heading", r#""heading" is read as "title""#),
        ("/slides/0/chart/type", r#""type" is read as "kind""#),
        ("/slides/0/chart/type", r#""donut" is read as "doughnut""#),
        (
            "/slides/0/chart/series/0/label",
            r#""label" is read as "name""#,
        ),
        (
            "/slides/0/chart/series/0/data",
            r#""data" is read as "values""#,
        ),
        (
            "/slides/1/bulletPoints",
            r#""bulletPoints" is read as "bullets""#,
        ),
    ] {
        assert!(told.contains(&(path.into(), message.into())), "{told:?}");
    }
    assert_eq!(told.len(), 6, "{told:?}");

    // Files are looked up by the name that is meant.
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "content": {"type": "picture", "path": "a.png", "file": null, "alt": "A"}}, {"title": "U", "content": {"type": "picture", "src": "a.png", "url": null, "alt": "A"}}]});
    let look = |value: &Value| {
        let mut assets = Assets::new();
        assert_eq!(value["slides"][0]["content"]["src"], "a.png");
        assert_eq!(value["slides"][1]["content"]["src"], "a.png");
        assets.insert("a.png".into(), solid_png(800, 600, [1, 2, 3, 255]));
        assets
    };
    let out = kheru::render_looking_up(doc.to_string().as_bytes(), None, &look, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);

    // A chart among other content has a type and a kind.
    let (out, pkg) = made(
        &json!({"slides": [{"title": "T", "content": {"type": "chart", "chartType": "pie chart",
        "categories": ["a"], "series": [{"values": [1]}]}}]}),
    );
    assert!(text(&pkg, "/ppt/charts/chart1.xml").contains("<c:pieChart>"));
    assert_eq!(out.warnings.len(), 2, "{:?}", out.warnings);

    // What could mean something else is not taken, nor what would be lost.
    for (slide, word) in [
        (
            json!({"title": "T", "content": {"type": "equation", "Tex": "a"}}),
            "Tex",
        ),
        (
            json!({"title": "T", "content": {"type": "shape", "shape": "rect", "label": "a"}}),
            "label",
        ),
        (
            json!({"title": "T", "layout": "title chart"}),
            "title chart",
        ),
        (
            json!({"title": "T", "chart": {"kind": "bar", "categories": ["a"], "series": [{"text_color": "#FFFFFF", "values": [1]}]}}),
            "text_color",
        ),
    ] {
        let doc = json!({"kheru": 1, "slides": [slide]});
        let e = kheru::check(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_err();
        assert!(e.to_string().contains(word), "{e}");
    }
    for doc in [
        json!({"kheru": 1, "Slides": []}),
        json!({"kheru": 1, "edit": "a.pptx", "changes": [{"slide": 1, "note": "I fixed the year", "label": "Year"}]}),
    ] {
        kheru::check(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_err();
    }

    // Nothing is guessed where both are there.
    let doc = json!({"kheru": 1, "slides": [{"title": "T", "chart": {"kind": "bar", "type": "pie", "categories": ["a"], "series": [{"values": [1]}]}}]});
    let e = kheru::check(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("\"type\" is not a property"), "{e}");
}
