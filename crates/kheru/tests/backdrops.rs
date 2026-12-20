//! Pictures behind slides, the veil that keeps text on them readable, and
//! dark slides among light ones.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, Problem, render};
use kheru_ooxml::image::{draw_png, solid_png};
use serde_json::{Value, json};

fn assets() -> Assets {
    let mut assets = Assets::new();
    assets.insert("dark.png".into(), solid_png(64, 36, [10, 14, 30, 255]));
    assets.insert("light.png".into(), solid_png(64, 36, [245, 245, 240, 255]));
    // Light on the left, dark on the right.
    let halves = draw_png(64, 36, |x, _| {
        let v = if x < 32 { 250 } else { 5 };
        [v, v, v, 255]
    });
    assets.insert("halves.png".into(), halves);
    assets
}

fn try_with(doc: &Value, assets: &Assets) -> Result<Output, Vec<Problem>> {
    let mut doc = doc.clone();
    doc["kheru"] = json!(1);
    render(doc.to_string().as_bytes(), assets, &Limits::default()).map_err(|f| f.problems)
}

/// The only slide, and the warnings.
fn slide(slide: &Value) -> (String, Vec<Problem>) {
    let out = try_with(&json!({"slides": [slide]}), &assets()).unwrap_or_else(|p| panic!("{p:?}"));
    (
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml"),
        out.warnings,
    )
}

fn veil(slide: &str) -> Option<&str> {
    let from = slide.find("name=\"Shade")?;
    let rest = &slide[from..];
    Some(&rest[..rest.find("</p:sp>")?])
}

#[test]
fn a_veil_lies_between_the_picture_and_the_text() {
    let (xml, warnings) = slide(&json!({"title": "Short", "layout": "statement",
        "background_picture": "dark.png"}));
    assert_eq!(warnings, Vec::new());
    let at = veil(&xml).expect("a veil");
    // It fades away from the text, is no content, and lies below all else.
    assert!(at.contains("<a:gradFill"), "{at}");
    assert!(at.contains("decorative"), "{at}");
    assert!(xml.find("name=\"Shade") < xml.find("type=\"title\""));
    assert_eq!(xml.matches("<p:sp>").count(), 2);
}

#[test]
fn a_full_slide_gets_an_even_veil() {
    let (xml, _) = slide(
        &json!({"title": "Figures", "background_picture": "dark.png", "numbers": [
        {"value": "1", "label": "a"}, {"value": "2", "label": "b"}]}),
    );
    let at = veil(&xml).expect("a veil");
    assert!(!at.contains("<a:gradFill"), "{at}");
    assert!(at.contains("<a:alpha val=\"84000\"/>"), "{at}");
}

#[test]
fn the_veil_can_be_chosen() {
    let with = |shade: f64| {
        json!({"title": "Short", "bullets": ["A point"],
        "background_picture": {"src": "dark.png", "shade": shade}})
    };
    let (xml, warnings) = slide(&with(0.0));
    assert!(veil(&xml).is_none());
    // The text of the layout would be dark on a dark picture.
    assert_eq!(warnings, Vec::new());
    assert_eq!(
        xml.matches("<a:schemeClr val=\"bg1\"/>").count(),
        4,
        "{xml}"
    );
    let (xml, warnings) = slide(&with(1.0));
    assert!(veil(&xml).unwrap().contains("gradFill"));
    assert_eq!(warnings, Vec::new());
    for bad in [-0.1, 1.1, 1e300] {
        let errors = try_with(&json!({"slides": [with(bad)]}), &assets()).unwrap_err();
        assert_eq!(errors[0].path, "/slides/0/background_picture/shade");
    }
}

#[test]
fn the_place_of_the_text_on_the_picture_counts() {
    let at = |x: &str| {
        let (_, warnings) = slide(&json!({"layout": "blank", "title": "Halves",
            "background_picture": {"src": "halves.png", "shade": 0},
            "elements": [{"type": "text", "content": "Words on it", "x": x, "y": "40%", "width": "30%", "height": "10%"}]}));
        warnings.iter().any(|w| w.message.contains("contrast"))
    };
    assert!(!at("5%"));
    assert!(at("65%"));
}

#[test]
fn what_is_wrong_with_a_picture_is_said_where_it_is_named() {
    let of = |picture: Value| {
        try_with(
            &json!({"slides": [{"title": "T", "background_picture": picture}]}),
            &assets(),
        )
        .unwrap_err()
        .remove(0)
        .path
    };
    assert_eq!(of(json!("none.png")), "/slides/0/background_picture");
    assert_eq!(
        of(json!({"src": "none.png"})),
        "/slides/0/background_picture/src"
    );
    assert_eq!(of(json!({"shade": 1})), "/slides/0/background_picture");
    assert_eq!(of(json!(7)), "/slides/0/background_picture");
}

#[test]
fn small_print_stays_away_from_a_large_picture() {
    let footer = |layout: &str, own: Option<bool>| {
        let mut s = json!({"layout": layout, "title": "Words", "background_picture": "dark.png", "tone": "dark"});
        if let Some(own) = own {
            s["footer"] = json!(own);
        }
        let doc = json!({"footer": {"text": "Small print"}, "slides": [{"title": "First"}, s]});
        let out = try_with(&doc, &assets()).unwrap_or_else(|p| panic!("{p:?}"));
        text(&sound(&out.pptx), "/ppt/slides/slide2.xml").contains("Small print")
    };
    assert!(!footer("statement", None));
    assert!(footer("statement", Some(true)));
    assert!(!footer("title_only", None));
    assert!(footer("title_only", Some(true)));
}

#[test]
fn a_dark_slide_turns_the_colours_of_the_theme_around() {
    let (xml, warnings) = slide(&json!({"title": "At night", "bullets": ["A point"],
        "tone": "dark"}));
    assert_eq!(warnings, Vec::new());
    assert!(xml.contains("<a:overrideClrMapping bg1=\"dk1\" tx1=\"lt1\" bg2=\"dk2\" tx2=\"lt2\""));
    // The background of the master would stay as it is otherwise.
    assert!(xml.contains("<p:bg>"), "{xml}");
    // A slide that is light already stays as it is.
    let (xml, _) = slide(&json!({"title": "By day", "bullets": ["A point"], "tone": "light"}));
    assert!(xml.contains("<a:masterClrMapping/>"));
}

#[test]
fn an_accent_that_is_lost_in_the_dark_gives_way() {
    let of = |accent: &str| {
        let doc = json!({"theme": {"colors": {"accent1": accent}}, "slides": [{"title": "At night",
            "tone": "dark", "bullets": ["A point"]}]});
        let out = try_with(&doc, &Assets::new()).unwrap_or_else(|p| panic!("{p:?}"));
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml")
    };
    assert!(of("#FFC400").contains("accent1=\"accent1\""));
    let dark = of("#101840");
    assert!(!dark.contains("accent1=\"accent1\""), "{dark}");
    // Every accent of the theme still has its place.
    for i in 1..=6 {
        assert!(dark.contains(&format!("=\"accent{i}\"")), "{dark}");
    }
}

#[test]
fn a_layout_with_its_own_colour_does_not_turn() {
    let doc = json!({"slides": [{"title": "First"},
        {"layout": "section", "title": "Part", "tone": "light"},
        {"layout": "section", "title": "Part two", "tone": "dark"}]});
    let out = try_with(&doc, &Assets::new()).unwrap_or_else(|p| panic!("{p:?}"));
    let paths: Vec<&str> = out.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(paths, ["/slides/1/tone"]);
}

#[test]
fn slides_turn_in_a_template_too() {
    let template = try_with(&json!({"slides": [{"title": "Old"}]}), &Assets::new())
        .unwrap()
        .pptx;
    let mut assets = assets();
    assets.insert("company.pptx".into(), template);
    let doc = json!({"template": "company.pptx", "slides": [{"title": "First"},
        {"title": "At night", "bullets": ["A point"], "tone": "dark", "background_picture": "dark.png"}]});
    let out = try_with(&doc, &assets).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(out.warnings, Vec::new());
    let xml = text(&sound(&out.pptx), "/ppt/slides/slide2.xml");
    assert!(xml.contains("<a:overrideClrMapping bg1=\"dk1\" tx1=\"lt1\""));
    assert!(veil(&xml).is_some());
}

#[test]
fn the_panel_of_a_title_slide_does_not_hide_the_picture() {
    let of = |s: Value| slide(&s).0.contains("showMasterSp=\"0\"");
    assert!(of(
        json!({"layout": "title", "title": "T", "background_picture": "dark.png"})
    ));
    assert!(!of(json!({"layout": "title", "title": "T"})));
}

/// A photo with the note that it is to be turned by a quarter.
fn on_its_side() -> Vec<u8> {
    let ridge = include_bytes!("../../../examples/ridge.jpg");
    let mut turned = ridge[..2].to_vec();
    turned.extend_from_slice(
        b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    );
    turned.extend_from_slice(&ridge[2..]);
    turned
}

#[test]
fn a_photo_that_lies_on_its_side_is_turned() {
    let mut assets = assets();
    assets.insert("phone.jpg".into(), on_its_side());
    let doc = json!({"slides": [
        {"title": "T", "background_picture": "phone.jpg", "tone": "dark"},
        {"title": "U", "elements": [{"type": "picture", "src": "phone.jpg", "alt": "A ridge",
            "fit": "contain", "x": 100, "y": 100, "width": 300, "height": 300}]}]});
    let out = try_with(&doc, &assets).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let photos: Vec<&str> = pkg.names().filter(|n| n.ends_with(".jpeg")).collect();
    assert_eq!(photos.len(), 1);
    let photo = &pkg.get(photos[0]).unwrap().data;
    assert!(!kheru_ooxml::image::lies_wrong(photo));
    let size = |data: &[u8]| {
        let info = kheru_ooxml::image::sniff(data, 20_000, &kheru_ooxml::Limits::default());
        info.map(|i| (i.width, i.height)).unwrap()
    };
    let (w, h) = size(&on_its_side());
    assert_eq!(size(photo), (h, w));
    assert_eq!(try_with(&doc, &assets).unwrap().pptx, out.pptx);
}

#[test]
fn a_photo_that_cannot_be_turned_is_told() {
    let mut broken = on_its_side();
    // Its size is known, but there is nothing to be seen.
    let size = broken
        .windows(2)
        .position(|w| matches!(w, [0xFF, 0xC0 | 0xC2]));
    broken.truncate(size.unwrap() + 19);
    let mut assets = assets();
    assets.insert("phone.jpg".into(), broken);
    let doc = json!({"slides": [{"title": "T", "background_picture": "phone.jpg"}]});
    let out = try_with(&doc, &assets).unwrap_or_else(|p| panic!("{p:?}"));
    let told = |w: &Problem| {
        w.path == "/slides/0/background_picture" && w.message.contains("stored turned")
    };
    assert!(out.warnings.iter().any(told), "{:?}", out.warnings);
}

/// The first slide with the pictures of `assets`, and the warnings.
fn slide_with(slide: &Value, name: &str, data: Vec<u8>) -> (String, Vec<Problem>) {
    let mut assets = assets();
    assets.insert(name.into(), data);
    let out = try_with(&json!({"slides": [slide]}), &assets).unwrap_or_else(|p| panic!("{p:?}"));
    let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    (xml, out.warnings)
}

#[test]
fn the_worst_place_of_a_restless_picture_counts() {
    // On average grey, but black and white from point to point.
    let board = draw_png(640, 360, |x, y| {
        let v = if (x / 2 + y / 2) % 2 == 0 { 255 } else { 0 };
        [v, v, v, 255]
    });
    // Kheru looks into a drawing as well.
    let drawing = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900"><pattern id="p" width="10" height="10" patternUnits="userSpaceOnUse"><rect width="10" height="10" fill="#fff"/><rect width="5" height="10"/></pattern><rect width="1600" height="900" fill="url(#p)"/></svg>"##;
    for (name, data) in [("board.png", board), ("drawing.svg", drawing.to_vec())] {
        for tone in ["light", "dark"] {
            let of = |shade: f64| {
                let s = json!({"title": "Short", "bullets": ["A point"], "tone": tone,
                    "background_picture": {"src": name, "shade": shade}});
                slide_with(&s, name, data.clone())
                    .1
                    .iter()
                    .any(|w| w.message.contains("contrast"))
            };
            assert!(of(0.1), "{name} {tone}");
            assert!(!of(1.0), "{name} {tone}");
        }
    }
}

#[test]
fn a_drawing_behind_a_slide_gets_advice_that_fits() {
    let drawing = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900"><rect width="1600" height="900" fill="#000"/><text y="90" font-family="Papyrus">a</text></svg>"##;
    let s = json!({"title": "Short", "background_picture": {"src": "drawing.svg"}});
    let (_, warnings) = slide_with(&s, "drawing.svg", drawing.to_vec());
    let hint = warnings
        .iter()
        .find(|w| w.message.contains("SVG"))
        .and_then(|w| w.hint.as_deref())
        .expect("a hint");
    // There is no "fallback" here.
    assert!(!hint.contains("fallback"), "{hint}");
}

#[test]
fn the_veil_has_the_colour_that_was_given() {
    let (xml, warnings) = slide(
        &json!({"title": "Short", "bullets": ["A point"], "tone": "dark",
        "background": "#203040", "background_picture": "light.png"}),
    );
    assert_eq!(warnings, Vec::new());
    assert!(veil(&xml).unwrap().contains("203040"), "{xml}");
}

#[test]
fn a_background_that_fights_the_tone_is_told() {
    let of = |color: &str| {
        slide(&json!({"title": "Short", "tone": "dark", "background": color}))
            .1
            .iter()
            .any(|w| w.path == "/slides/0/tone")
    };
    assert!(of("#FFFFFF"));
    assert!(!of("#101820"));
}

#[test]
fn links_can_be_read_in_the_dark() {
    let (xml, warnings) = slide(&json!({"title": "Short", "tone": "dark", "bullets": [
        [{"type": "link", "to": "https://example.com", "text": "A link"}]]}));
    assert_eq!(warnings, Vec::new());
    assert!(!xml.contains("hlink=\"hlink\""), "{xml}");
}

#[test]
fn text_across_a_gradient_is_checked_where_it_is_worst() {
    // Black to white from left to right, or turned around with its shape.
    let of = |rotate: f64, x: &str| {
        slide(&json!({"layout": "blank", "title": "Words", "elements": [
            {"type": "shape", "shape": "rectangle", "x": "0%", "y": "30%", "width": "100%", "height": "40%",
             "rotate": rotate, "fill": {"kind": "linear", "angle": 0, "stops": ["#000000", "#FFFFFF"]}},
            {"type": "text", "content": "Words", "color": "#FFFFFF",
             "x": x, "y": "45%", "width": "12%", "height": "10%"}]}))
        .1
        .iter()
        .any(|w| w.path == "/slides/0/elements/1" && w.message.contains("contrast"))
    };
    assert!(!of(0.0, "3%") && of(0.0, "85%"));
    assert!(of(180.0, "3%") && !of(180.0, "85%"));
}

/// The colour of the run with this text, if it has one of its own.
fn color_of<'a>(xml: &'a str, text: &str) -> Option<&'a str> {
    let end = xml
        .find(&format!("<a:t>{text}</a:t>"))
        .unwrap_or_else(|| panic!("no {text} in {xml}"));
    let run = &xml[xml[..end].rfind("<a:r>").unwrap()..end];
    let from = run.find("Clr val=\"")? + 9;
    Some(&run[from..from + run[from..].find('"').unwrap()])
}

#[test]
fn a_gradient_is_looked_at_where_the_text_is() {
    let of = |kind: Value| {
        let (xml, warnings) = slide(&json!({"title": "Words", "bullets": ["One"],
            "background": kind}));
        assert_eq!(warnings, Vec::new());
        color_of(&xml, "Words").map(str::to_owned)
    };
    let stops = json!(["#202020", "#FFFFFF", "#FFFFFF", "#FFFFFF"]);
    // Dark at the top, where the title is, at the bottom and in the middle.
    let title = of(json!({"kind": "linear", "angle": 90, "stops": stops}));
    assert_eq!(title.as_deref(), Some("bg1"));
    assert_eq!(
        of(json!({"kind": "linear", "angle": 270, "stops": stops})),
        None
    );
    assert_eq!(of(json!({"kind": "radial", "stops": stops})), None);
}

#[test]
fn a_dark_background_makes_a_dark_slide() {
    let (xml, warnings) = slide(
        &json!({"title": "Words", "background": "#101010", "content": [
        {"type": "cards", "items": [{"title": "A", "text": "b"}, {"title": "C", "text": "d"}]}]}),
    );
    assert_eq!(warnings, Vec::new());
    assert!(xml.contains("<a:overrideClrMapping bg1=\"dk1\" tx1=\"lt1\""));
    // A colour of the theme stays the one that was asked for.
    let (xml, warnings) = slide(&json!({"title": "Words", "background": "text"}));
    assert_eq!(warnings, Vec::new());
    assert!(
        xml.contains("<p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/>"),
        "{xml}"
    );
    let (xml, _) = slide(&json!({"title": "Words", "background": "#F0F0F0"}));
    assert!(xml.contains("<a:masterClrMapping/>"));
}

#[test]
fn words_are_judged_one_by_one_and_chosen_colours_stay() {
    let (xml, _) = slide(
        &json!({"title": ["Word ", {"type": "highlight", "text": "marked"}, " here"],
        "tone": "dark", "background": "#333333"}),
    );
    assert_eq!(color_of(&xml, "Word "), None);
    assert_eq!(color_of(&xml, " here"), None);
    assert!(xml.contains("<a:t>marked</a:t>"));
    let dark = json!({"src": "dark.png", "shade": 0});
    let (xml, warnings) = slide(&json!({"background_picture": dark, "title": ["We ",
        {"type": "span", "color": "#24408F", "text": "grew"}, " a lot ",
        {"type": "span", "color": "text", "text": "then"}]}));
    assert_eq!(color_of(&xml, "We "), Some("bg1"));
    assert_eq!(color_of(&xml, " a lot "), Some("bg1"));
    assert_eq!(color_of(&xml, "grew"), Some("24408F"));
    assert_ne!(color_of(&xml, "then"), Some("bg1"));
    assert!(warnings.iter().any(|w| w.message.contains("contrast")));
}

#[test]
fn a_few_stars_do_not_make_a_night_bright() {
    let stars = draw_png(640, 360, |x, y| {
        let v = if (x * 7 + y * 13) % 97 == 0 { 255 } else { 0 };
        [v, v, v, 255]
    });
    let s = json!({"title": "Words", "tone": "dark",
        "background_picture": {"src": "stars.png", "shade": 0}});
    let (xml, warnings) = slide_with(&s, "stars.png", stars);
    assert_eq!(warnings, Vec::new());
    assert_eq!(color_of(&xml, "Words"), None);
}

#[test]
fn where_a_photo_was_taken_stays_at_home() {
    let ridge = include_bytes!("../../../examples/ridge.jpg");
    let mut noted = ridge[..2].to_vec();
    noted.extend_from_slice(b"\xFF\xE1\x00\x15Exif\0\0GPS 48.1 11.5");
    noted.extend_from_slice(&ridge[2..]);
    noted.extend_from_slice(b"a short film");
    let mut assets = assets();
    assets.insert("phone.jpg".into(), noted);
    let doc = json!({"slides": [{"title": "T", "background_picture": "phone.jpg"}]});
    let out = try_with(&doc, &assets).unwrap_or_else(|p| panic!("{p:?}"));
    let pkg = sound(&out.pptx);
    let name = pkg.names().find(|n| n.ends_with(".jpeg")).unwrap();
    let photo = &pkg.get(name).unwrap().data;
    let has = |w: &[u8]| photo.windows(w.len()).any(|x| x == w);
    assert!(!has(b"GPS 48.1") && !has(b"a short film"));
    // What is seen is the same.
    let colors = |data: &[u8]| {
        let info = kheru_ooxml::image::sniff(data, 20_000, &kheru_ooxml::Limits::default());
        kheru_view::colors(data, &info.unwrap(), 16, 9).unwrap()
    };
    assert_eq!(colors(photo), colors(ridge));
}

#[test]
fn text_read_from_the_right_is_checked_where_it_stands() {
    let warnings = |align: Option<&str>| {
        let mut words = json!({"type": "text", "content": "שלום עולם", "x": 80, "y": 110,
            "width": 790, "height": 60, "color": "#FFFFFF", "dir": "rtl", "size": 32});
        if let Some(align) = align {
            words["align"] = json!(align);
        }
        slide(&json!({"layout": "blank", "title": "T", "elements": [
            {"type": "shape", "x": 480, "y": 100, "width": 400, "height": 100, "fill": "#000000"},
            words]}))
        .1
        .len()
    };
    // White on the black half, or beside it.
    assert_eq!(warnings(None), 0);
    assert_eq!(warnings(Some("right")), 0);
    assert_eq!(warnings(Some("left")), 1);
}
