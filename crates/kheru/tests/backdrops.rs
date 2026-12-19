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
    // Dark text on a dark picture.
    assert!(
        warnings
            .iter()
            .any(|w| w.path == "/slides/0/title" && w.message.contains("contrast")),
        "{warnings:?}"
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

#[test]
fn a_photo_that_lies_on_its_side_is_noticed() {
    let mut assets = assets();
    let ridge = include_bytes!("../../../examples/ridge.jpg");
    let mut turned = ridge[..2].to_vec();
    turned.extend_from_slice(
        b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    );
    turned.extend_from_slice(&ridge[2..]);
    assets.insert("phone.jpg".into(), turned);
    let doc = json!({"slides": [{"title": "T", "background_picture": "phone.jpg"}]});
    let out = try_with(&doc, &assets).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert_eq!(out.warnings[0].path, "/slides/0/background_picture");
}
