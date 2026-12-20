//! Slides drawn as pictures: what is to be seen, and that files someone
//! made up do no harm.

mod common;
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, render};
use kheru_ooxml::opc::Package;
use kheru_view::{Limits, Options, Picture, count, draw, sheet};

fn assets() -> Assets {
    let mut all = Assets::new();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if !name.ends_with(".json") {
            all.insert(name, std::fs::read(entry.path()).unwrap());
        }
    }
    all
}

fn make(json: &str) -> Vec<u8> {
    render(json.as_bytes(), &assets(), &kheru::Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn small() -> Options {
    Options {
        width: 320,
        slides: Vec::new(),
    }
}

fn one(json: &str) -> Picture {
    let options = Options {
        width: 1280,
        slides: vec![1],
    };
    draw(&make(json), &options, &Limits::default())
        .unwrap()
        .remove(0)
}

/// The colour at a place given in shares of the slide.
fn at(p: &Picture, x: f64, y: f64) -> [u8; 3] {
    let i = ((y * p.height as f64) as usize * p.width + (x * p.width as f64) as usize) * 4;
    [p.pixels[i], p.pixels[i + 1], p.pixels[i + 2]]
}

#[test]
fn every_example_is_drawn() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if !name.ends_with(".json") {
            continue;
        }
        let pptx = make(&std::fs::read_to_string(entry.path()).unwrap());
        let limits = Limits::default();
        let pictures = draw(&pptx, &small(), &limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(pictures.len(), count(&pptx, &limits).unwrap());
        for p in &pictures {
            assert_eq!((p.width, p.height), (320, 180), "{name}");
            assert_eq!(p.pixels.len(), 320 * 180 * 4);
            // Something is there, and nothing is see-through.
            let first = &p.pixels[..4];
            assert!(
                p.pixels.as_chunks::<4>().0.iter().any(|c| c != first),
                "{name}"
            );
            assert!(
                p.pixels.as_chunks::<4>().0.iter().all(|c| c[3] == 255),
                "{name}"
            );
            assert_eq!(p.notes, Vec::<String>::new(), "{name}, slide {}", p.number);
        }
        seen += 1;
    }
    assert!(seen >= 12);
}

#[test]
fn shapes_are_where_the_json_puts_them() {
    let p = one(r##"{"kheru": 1, "slides": [{"layout": "blank",
        "background": "#102030", "elements": [
        {"type": "shape", "x": 96, "y": 54, "width": 192, "height": 108, "fill": "#ff0000"},
        {"type": "shape", "shape": "ellipse", "x": 480, "y": 270, "width": 192, "height": 108, "fill": "#00ff00"}
        ]}]}"##);
    assert_eq!(at(&p, 0.05, 0.05), [0x10, 0x20, 0x30]);
    assert_eq!(at(&p, 0.2, 0.2), [255, 0, 0]);
    assert_eq!(at(&p, 0.101, 0.101), [255, 0, 0]);
    assert_eq!(at(&p, 0.6, 0.6), [0, 255, 0]);
    // The corner of what is round stays free.
    assert_eq!(at(&p, 0.505, 0.505), [0x10, 0x20, 0x30]);
}

#[test]
fn the_row_above_a_total_knows_of_its_line() {
    let json = r#"{"kheru": 1, "slides": [{"title": "T", "table": {
        "header": [["A", "B"]], "rows": [["1", "2"], [{"type": "cell", "content": "both", "colspan": 2}]],
        "footer": [["Sum", "3"]]}}]}"#;
    let xml = text(&sound(&make(json)), "/ppt/slides/slide1.xml");
    let rows: Vec<&str> = xml.split("<a:tr ").skip(1).collect();
    let side = |row: &str, name: &str| {
        let start = row.find(&format!("<a:{name}")).unwrap();
        let end = row[start..].find(&format!("</a:{name}>")).unwrap();
        row[start + name.len() + 3..start + end].to_owned()
    };
    let above = side(rows[3], "lnT");
    assert!(above.contains("solidFill"), "{above}");
    assert_eq!(side(rows[2], "lnB"), above);
}

#[test]
fn limits_are_kept() {
    let pptx = make(r#"{"kheru": 1, "slides": [{"title": "One"}, {"title": "Two"}]}"#);
    let run = |width: usize, slides: &[usize], limits: &Limits| {
        let options = Options {
            width,
            slides: slides.to_vec(),
        };
        draw(&pptx, &options, limits)
    };
    let limits = Limits::default();
    assert_eq!(run(100, &[2], &limits).unwrap()[0].number, 2);
    for (width, slides) in [
        (8, &[1][..]),
        (9000, &[1]),
        (usize::MAX, &[1]),
        (100, &[3]),
        (100, &[0]),
    ] {
        assert!(run(width, slides, &limits).is_err(), "{width} {slides:?}");
    }
    let few = Limits {
        max_slides: 1,
        ..Limits::default()
    };
    assert!(run(100, &[], &few).is_err());
    let hurry = Limits {
        max_time: Duration::ZERO,
        ..Limits::default()
    };
    assert!(run(100, &[], &hurry).unwrap_err().contains("too long"));
    assert!(draw(b"not a file", &small(), &limits).is_err());
}

#[test]
fn pictures_stand_side_by_side() {
    let pptx = make(r#"{"kheru": 1, "slides": [{"title": "1"}, {"title": "2"}, {"title": "3"}]}"#);
    let all = draw(&pptx, &small(), &Limits::default()).unwrap();
    let s = sheet(&all, 2).unwrap();
    assert!(s.width > 640 && s.height > 360 && s.width < 720 && s.height < 420);
    assert_eq!(s.pixels.len(), s.width * s.height * 4);
    assert!(sheet(&[], 2).is_none());
    assert_eq!(&s.png().unwrap()[1..4], b"PNG");
}

/// Numbers in a fixed order that looks like none.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const WILD: &[&str] = &[
    "",
    "0",
    "-1",
    "1",
    "-99999999999999999999",
    "9223372036854775807",
    "2147483647",
    "1e308",
    "NaN",
    "inf",
    "0.0000001",
    "16200000",
    "\u{1F600}",
    "rId1",
    "true",
];

/// Puts something else into some attributes and numbers.
fn spoil(xml: &str, dice: &mut Dice) -> String {
    let places: Vec<(usize, usize)> = xml
        .match_indices("=\"")
        .filter_map(|(i, _)| {
            let start = i + 2;
            Some((start, start + xml[start..].find('"')?))
        })
        .filter(|(s, e)| !xml[*s..*e].contains("://"))
        .collect();
    let mut chosen: Vec<(usize, usize)> = (0..1 + dice.roll(12))
        .filter_map(|_| places.get(dice.roll(places.len())).copied())
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    let mut out = String::new();
    let mut last = 0;
    for (s, e) in chosen {
        out.push_str(&xml[last..s]);
        out.push_str(WILD[dice.roll(WILD.len())]);
        last = e;
    }
    out.push_str(&xml[last..]);
    out
}

#[test]
fn spoiled_files_neither_crash_nor_take_long() {
    let limits = Limits {
        max_time: Duration::from_secs(5),
        ..Limits::default()
    };
    let options = Options {
        width: 160,
        slides: Vec::new(),
    };
    let rounds = std::env::var("KHERU_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(6);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for name in [
        "gallery",
        "drawings",
        "technical",
        "business-figures",
        "effects",
        "diagrams",
    ] {
        let json = std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap();
        let whole = Package::read(&make(&json), &kheru_ooxml::Limits::default()).unwrap();
        let parts: Vec<String> = whole
            .names()
            .filter(|n| n.ends_with(".xml") && n.starts_with("/ppt/"))
            .map(str::to_owned)
            .collect();
        for round in 0..rounds {
            let mut pkg = whole.clone();
            for part in &parts {
                if dice.roll(3) > 0 {
                    let xml = spoil(&text(&pkg, part), &mut dice);
                    pkg.get_mut(part).unwrap().data = xml.into_bytes();
                }
            }
            let start = Instant::now();
            let _ = draw(&pkg.write().unwrap(), &options, &limits);
            let took = start.elapsed();
            assert!(took < Duration::from_secs(60), "{name} {round}: {took:?}");
        }
    }
}

const SLIDE: &str = "/ppt/slides/slide1.xml";

/// Draws a slide after its XML was changed by hand.
fn by_hand(json: &str, change: impl Fn(&mut Package)) -> (Picture, Duration) {
    let mut pkg = Package::read(&make(json), &kheru_ooxml::Limits::default()).unwrap();
    change(&mut pkg);
    let options = Options {
        width: 400,
        slides: vec![1],
    };
    let start = Instant::now();
    let p = draw(&pkg.write().unwrap(), &options, &Limits::default())
        .unwrap()
        .remove(0);
    (p, start.elapsed())
}

/// A blank slide with these shapes on it.
fn with_shapes(shapes: &str) -> (Picture, Duration) {
    by_hand(r#"{"kheru": 1, "slides": [{"layout": "blank"}]}"#, |pkg| {
        let xml = text(pkg, SLIDE).replace("</p:spTree>", &format!("{shapes}</p:spTree>"));
        pkg.get_mut(SLIDE).unwrap().data = xml.into_bytes();
    })
}

fn shape(x: u32, y: u32, w: u32, h: u32, inner: &str, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="90" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>{inner}</p:spPr>{body}</p:sp>"#,
        x * 12_700,
        y * 12_700,
        w * 12_700,
        h * 12_700
    )
}

const RECT: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;

#[test]
fn the_fill_of_a_group_goes_over_the_whole_group() {
    let one = |x| shape(x, 100, 200, 200, &format!("{RECT}<a:grpFill/>"), "");
    let (p, _) = with_shapes(&format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="80" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>
        <a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="7620000" cy="2540000"/><a:chOff x="1270000" y="1270000"/><a:chExt cx="7620000" cy="2540000"/></a:xfrm>
        <a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>
        </p:grpSpPr>{}{}</p:grpSp>"#,
        one(100),
        one(500)
    ));
    // The right end of the first shape is still far from blue.
    let (a, b, c) = (at(&p, 0.11, 0.3), at(&p, 0.305, 0.3), at(&p, 0.72, 0.3));
    assert!(a[0] > 245 && a[2] < 70, "{a:?}");
    assert!(b[0] > b[2], "{b:?}");
    assert!(c[2] > 245 && c[0] < 70, "{c:?}");
}

#[test]
fn what_hostile_files_ask_for_ends_in_time() {
    // Text of a formula without an end.
    let formula = format!(
        r#"<p:txBody><a:bodyPr/><a:p><a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:rPr><m:nor/></m:rPr><m:t>{}</m:t></m:r></m:oMath></a14:m></a:p></p:txBody>"#,
        "x".repeat(300_000)
    );
    let (_, took) = with_shapes(&shape(10, 10, 100, 100, RECT, &formula));
    assert!(took < Duration::from_secs(20), "formula: {took:?}");
    // A word without an end in a narrow box.
    let word = format!(
        "<p:txBody><a:bodyPr/><a:p><a:r><a:t>{}</a:t></a:r></a:p></p:txBody>",
        "x".repeat(90_000)
    );
    let (_, took) = with_shapes(&shape(10, 10, 20, 100, RECT, &word));
    assert!(took < Duration::from_secs(30), "word: {took:?}");
    // Cells that all reach over the whole table.
    let n = 60;
    let row = format!(
        r#"<a:tr h="127000">{}</a:tr>"#,
        format!(r#"<a:tc rowSpan="{n}" gridSpan="{n}"><a:txBody><a:bodyPr/><a:p/></a:txBody><a:tcPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:tcPr></a:tc>"#).repeat(n)
    );
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="90" name="t"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="7620000" cy="7620000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid>{}</a:tblGrid>{}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        r#"<a:gridCol w="127000"/>"#.repeat(n),
        row.repeat(n)
    );
    let (p, took) = with_shapes(&table);
    assert!(took < Duration::from_secs(10), "table: {took:?}");
    assert_eq!(at(&p, 0.3, 0.3), [0, 255, 0]);
    // A radar with many empty series, each with large signs.
    let chart = r#"{"kheru": 1, "slides": [{"chart": {"kind": "radar", "categories": ["a", "b", "c"],
        "series": [{"name": "A", "values": [1, 2, 3]}]}}]}"#;
    let (p, took) = by_hand(chart, |pkg| {
        let name = pkg
            .names()
            .find(|n| n.contains("/charts/chart"))
            .unwrap()
            .to_owned();
        let xml = text(pkg, &name);
        let (a, b) = (
            xml.find("<c:ser>").unwrap(),
            xml.find("</c:ser>").unwrap() + 8,
        );
        let ser = r#"<c:ser><c:idx val="1"/><c:order val="1"/><c:marker><c:symbol val="circle"/><c:size val="72"/></c:marker><c:val><c:numLit><c:ptCount val="10000"/></c:numLit></c:val></c:ser>"#;
        let xml = format!("{}{}{}", &xml[..b], ser.repeat(200), &xml[b..]);
        assert!(a < b);
        pkg.get_mut(&name).unwrap().data = xml.into_bytes();
    });
    assert!(took < Duration::from_secs(60), "radar: {took:?}");
    assert!(
        p.notes.iter().any(|n| n.contains("too many points")),
        "{:?}",
        p.notes
    );
}

#[test]
fn what_is_not_drawn_is_said() {
    let body = r#"<p:txBody><a:bodyPr><a:prstTxWarp prst="textWave1"><a:avLst/></a:prstTxWarp></a:bodyPr><a:p><a:r><a:rPr><a:effectLst><a:glow rad="12700"><a:srgbClr val="FF0000"/></a:glow></a:effectLst></a:rPr><a:t>Hi</a:t></a:r></a:p></p:txBody>"#;
    let (p, _) = with_shapes(&shape(10, 10, 300, 100, RECT, body));
    for word in ["bent text", "effects of text"] {
        assert!(
            p.notes.iter().any(|n| n.contains(word)),
            "{word}: {:?}",
            p.notes
        );
    }
    let pie = r#"{"kheru": 1, "slides": [{"chart": {"kind": "column", "categories": ["a"], "series": [{"name": "A", "values": [1]}]}}]}"#;
    let (p, _) = by_hand(pie, |pkg| {
        let name = pkg
            .names()
            .find(|n| n.contains("/charts/chart"))
            .unwrap()
            .to_owned();
        let xml = text(pkg, &name).replace("</c:plotArea>", "<c:dTable/></c:plotArea>");
        pkg.get_mut(&name).unwrap().data = xml.into_bytes();
    });
    assert!(
        p.notes.iter().any(|n| n.contains("table below a chart")),
        "{:?}",
        p.notes
    );
}

/// Adds a part to the slide and gives the id it is named by.
fn related(pkg: &mut Package, name: &str, kind: &str, data: &[u8]) -> String {
    pkg.put(name, kind, data.to_vec()).unwrap();
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
    pkg.relate(SLIDE, rel, name)
}

#[test]
fn metafiles_and_ink_are_drawn() {
    let blank = r#"{"kheru": 1, "slides": [{"layout": "blank"}]}"#;
    let (p, _) = by_hand(blank, |pkg| {
        let emf = include_bytes!("../../kheru-view/tests/metafiles/own.emf");
        let ink = include_bytes!("../../kheru-view/tests/metafiles/ink.xml");
        let emf = related(pkg, "/ppt/media/m.emf", "image/x-emf", emf);
        let ink = related(pkg, "/ppt/ink/ink1.xml", "application/inkml+xml", ink);
        let picture = format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="70" name="m"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{emf}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="6096000" cy="4118919"/></a:xfrm>{RECT}</p:spPr></p:pic>"#
        );
        // A line of 284 points, whose frame begins at 500, 300.
        let ink = format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14"><p:contentPart r:id="{ink}"><p14:xfrm><a:off x="6350000" y="3810000"/><a:ext cx="64800" cy="4320"/></p14:xfrm></p:contentPart></mc:Choice></mc:AlternateContent>"#
        );
        let xml = text(pkg, SLIDE).replace("</p:spTree>", &format!("{picture}{ink}</p:spTree>"));
        pkg.get_mut(SLIDE).unwrap().data = xml.into_bytes();
    });
    // Without fonts at hand, Georgia is the only thing missing.
    assert!(
        matches!(&p.notes[..], [n] if n.contains("another font")),
        "{:?}",
        p.notes
    );
    // The first rectangle of the metafile, half as wide as the slide.
    let blue = at(&p, 0.04, 40.0 / 500.0 * 4_118_919.0 / 6_858_000.0);
    assert_eq!(blue, [0x30, 0x70, 0xC0]);
    let red = at(&p, 502.5 / 960.0, 300.0 / 540.0);
    assert!(red[0] > red[1] + 50 && red[0] > red[2] + 50, "{red:?}");
}
