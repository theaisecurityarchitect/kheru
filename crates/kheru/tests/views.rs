//! What slides look like that hold things Kheru does not write itself:
//! charts of all kinds, patterns, table styles and bent text of other
//! programs. The files are put together here, drawn, and looked at pixel by
//! pixel; what PowerPoint makes of them was compared by eye.

mod common;

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, Limits, render};
use kheru_ooxml::image::{draw_png, solid_png};
use kheru_ooxml::opc::Package;
use kheru_view::Picture;

const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
const BLUE: &str = r#"<a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>"#;

/// Draws a slide of 960 by 540 with these shapes and charts. The charts fill
/// the slide one after the other, in halves from left to right.
fn draw(shapes: &str, charts: &[String]) -> Picture {
    draw_with(charts, 960, |_| shapes.to_owned())
}

const SLIDE: &str = "/ppt/slides/slide1.xml";

/// The same for shapes that need parts of their own in the file.
fn draw_with(
    charts: &[String],
    width: usize,
    shapes: impl FnOnce(&mut Package) -> String,
) -> Picture {
    let options = kheru_view::Options {
        width,
        slides: Vec::new(),
    };
    let limits = kheru_view::Limits::default();
    let file = file_with(charts, shapes);
    kheru_view::draw(&file, &options, &limits)
        .unwrap()
        .remove(0)
}

/// The file itself.
fn file_with(charts: &[String], shapes: impl FnOnce(&mut Package) -> String) -> Vec<u8> {
    let json = r#"{"kheru": 1, "slides": [{"layout": "blank", "title": "T"}]}"#;
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let mut pkg = sound(&out.pptx);
    let name = SLIDE;
    let mut more = String::new();
    for (i, chart) in charts.iter().enumerate() {
        let part = format!("/ppt/charts/chart{}.xml", i + 1);
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{chart}</c:chart></c:chartSpace>"#
        );
        pkg.put_xml(
            &part,
            "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
            xml,
        )
        .unwrap();
        let id = pkg.relate(
            name,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart",
            &part,
        );
        let wide = 960 / charts.len();
        write!(
            more,
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{}" name="c"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{}" y="0"/><a:ext cx="{}" cy="6858000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{id}"/></a:graphicData></a:graphic></p:graphicFrame>"#,
            900 + i,
            i * wide * 12700,
            wide * 12700,
        )
        .unwrap();
    }
    let more = shapes(&mut pkg) + &more;
    let slide = text(&pkg, name).replace("</p:spTree>", &format!("{more}</p:spTree>"));
    pkg.get_mut(name).unwrap().data = slide.into_bytes();
    pkg.write().unwrap()
}

/// Puts a picture or ink into the file and says how a part calls it.
fn lay_in(pkg: &mut Package, source: &str, part: &str, data: Vec<u8>) -> String {
    let (kind, rel) = match part.rsplit_once('.').unwrap().1 {
        "png" => ("image/png", "image"),
        "svg" => ("image/svg+xml", "image"),
        _ => ("application/inkml+xml", "customXml"),
    };
    pkg.put(part, kind, data).unwrap();
    let rel = format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{rel}");
    pkg.relate(source, &rel, part)
}

fn at(p: &Picture, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width + x) * 4;
    [0, 1, 2].map(|c| p.pixels[i + c])
}

/// How many pixels of an area are like this.
fn count(
    p: &Picture,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    like: fn([u8; 3]) -> bool,
) -> usize {
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|(x, y)| like(at(p, *x, *y)))
        .count()
}

const ALL: (usize, usize, usize, usize) = (0, 0, 960, 540);
const LEFT: (usize, usize, usize, usize) = (0, 0, 480, 540);
const RIGHT: (usize, usize, usize, usize) = (480, 0, 960, 540);

fn red(c: [u8; 3]) -> bool {
    c[0] > 200 && c[1] < 60 && c[2] < 60
}
fn blue(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 60 && c[1] < 60
}
fn reddish(c: [u8; 3]) -> bool {
    c[0] > 60 && c[1] < c[0] / 2 && c[2] < c[0] / 2
}
fn inked(c: [u8; 3]) -> bool {
    c != [255, 255, 255]
}

fn numbers(tag: &str, values: &[f64]) -> String {
    let mut pts = String::new();
    for (i, v) in values.iter().enumerate() {
        write!(pts, r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#).unwrap();
    }
    format!(
        r#"<c:{tag}><c:numRef><c:f>S!A1</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{pts}</c:numCache></c:numRef></c:{tag}>"#,
        values.len()
    )
}

/// A series filled with a colour.
fn series(i: usize, fill: &str, values: &[f64], more: &str) -> String {
    format!(
        r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>Name {i}</c:v></c:tx><c:spPr>{fill}<a:ln w="38100">{fill}</a:ln></c:spPr>{more}{}</c:ser>"#,
        numbers("val", values)
    )
}

const IDS: &str = r#"<c:axId val="1"/><c:axId val="2"/>"#;

/// Two axes without labels or lines, so that nothing but the data is seen.
fn axes(kind: &str, scaling: &str) -> String {
    let one = |tag: &str, id: u8, pos: &str, scaling: &str| {
        format!(
            r#"<c:{tag}><c:axId val="{id}"/><c:scaling>{scaling}<c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="{pos}"/><c:crossAx val="{}"/></c:{tag}>"#,
            3 - id
        )
    };
    one(kind, 1, "b", if kind == "valAx" { scaling } else { "" }) + &one("valAx", 2, "l", scaling)
}

fn chart(plot: &str) -> String {
    format!(
        r#"<c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{plot}</c:plotArea><c:plotVisOnly val="1"/>"#
    )
}

fn bars(inner: &str) -> String {
    chart(&format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{inner}{IDS}</c:barChart>{}"#,
        axes("catAx", "")
    ))
}

/// A chart in space, seen from here.
fn space(kind: &str, view: &str, inner: &str) -> String {
    let axes = if kind == "pie3DChart" {
        String::new()
    } else {
        axes("catAx", "")
    };
    let ids = if axes.is_empty() { "" } else { IDS };
    format!(
        r#"<c:autoTitleDeleted val="1"/><c:view3D>{view}</c:view3D><c:plotArea><c:layout/><c:{kind}>{inner}{ids}</c:{kind}>{axes}</c:plotArea>"#
    )
}

#[test]
fn bubbles_are_as_large_as_powerpoint_makes_them() {
    let bubbles = |scale: u32| {
        let ser = format!(
            r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:spPr>{RED}</c:spPr>{}{}{}</c:ser>"#,
            numbers("xVal", &[1.0]),
            numbers("yVal", &[20.0]),
            numbers("bubbleSize", &[4.0])
        );
        chart(&format!(
            r#"<c:bubbleChart>{ser}<c:bubbleScale val="{scale}"/>{IDS}</c:bubbleChart>{}"#,
            axes("valAx", "")
        ))
    };
    // Measured in PowerPoint: 112.5 points across in a chart of 500, which
    // is 108 in one of 480.
    let across = |scale| {
        let p = draw("", &[bubbles(scale), bubbles(scale)]);
        let area = count(&p, LEFT, red) as f64;
        (area / std::f64::consts::PI).sqrt() * 2.0
    };
    let [one, two] = [across(100), across(200)];
    assert!((one - 108.0).abs() < 2.0, "{one}");
    assert!((two / one - 145.5 / 90.0).abs() < 0.03, "{two}");
}

#[test]
fn a_table_stands_below_its_chart() {
    let ser = series(0, RED, &[4.0, 8.0], "");
    let with = bars(&ser).replace(
        "</c:plotArea>",
        r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="1"/></c:dTable></c:plotArea>"#,
    );
    let p = draw("", &[bars(&ser), with]);
    // The bars end higher where there is a table, and its lines are below.
    let low = |x0, x1| {
        (0..540)
            .rev()
            .find(|y| count(&p, (x0, *y, x1, y + 1), red) > 60)
            .unwrap()
    };
    let bottom = low(480, 960);
    assert!(low(0, 480) > bottom + 10);
    assert!(count(&p, (480, bottom + 8, 960, 540), inked) > 500);
}

#[test]
fn small_slices_go_into_a_second_pie() {
    let own: String = (0..4)
        .map(|i| {
            let fill = if i < 2 { RED } else { BLUE };
            format!(r#"<c:dPt><c:idx val="{i}"/><c:spPr>{fill}</c:spPr></c:dPt>"#)
        })
        .collect();
    let p = draw(
        "",
        &[chart(&format!(
            r#"<c:ofPieChart><c:ofPieType val="pie"/><c:varyColors val="1"/>{}<c:gapWidth val="100"/><c:splitType val="pos"/><c:splitPos val="2"/><c:secondPieSize val="75"/><c:serLines/></c:ofPieChart>"#,
            series(0, RED, &[10.0, 8.0, 1.0, 1.0], &own)
        ))],
    );
    assert!(count(&p, LEFT, red) > 20_000);
    assert_eq!(count(&p, RIGHT, red), 0);
    assert!(count(&p, RIGHT, blue) > 5_000);
}

#[test]
fn charts_in_space_are_seen_from_the_side() {
    let front = r#"<c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/>"#;
    let one = series(0, RED, &[4.0, 7.0, 5.0], "");
    let column = format!(
        r#"<c:barDir val="col"/><c:grouping val="clustered"/>{one}<c:gapWidth val="100"/>"#
    );
    let p = draw(
        "",
        &[
            bars(&format!("{one}<c:gapWidth val=\"100\"/>")),
            space("bar3DChart", front, &column),
        ],
    );
    // A flat bar has one colour, a body has a front, a side and a top.
    let shades = |area: (usize, usize, usize, usize)| {
        let mut all = std::collections::BTreeMap::new();
        for y in area.1..area.3 {
            for x in area.0..area.2 {
                let c = at(&p, x, y);
                if reddish(c) {
                    *all.entry(c).or_insert(0) += 1;
                }
            }
        }
        all.values().filter(|n| **n > 1500).count()
    };
    assert_eq!(shades(LEFT), 1);
    assert_eq!(shades(RIGHT), 3);

    // Pies, lines, areas and surfaces are there as well, whatever the view.
    let grouped = format!(r#"<c:grouping val="standard"/>{one}"#);
    for view in [
        front,
        r#"<c:rotX val="30"/><c:rotY val="200"/><c:rAngAx val="0"/><c:perspective val="30"/>"#,
        r#"<c:rotX val="-40"/><c:rotY val="340"/><c:rAngAx val="0"/><c:perspective val="200"/>"#,
        r#"<c:rotX val="90"/><c:rotY val="0"/><c:hPercent val="500"/><c:depthPercent val="20"/><c:rAngAx val="0"/>"#,
    ] {
        for (kind, inner) in [
            ("bar3DChart", &column),
            ("pie3DChart", &one),
            ("line3DChart", &grouped),
            ("area3DChart", &grouped),
        ] {
            let p = draw("", &[space(kind, view, inner)]);
            assert!(count(&p, ALL, reddish) > 100, "{kind} {view}");
        }
    }
    let rows: String = (0..3)
        .map(|i| series(i, RED, &[1.0, 5.0, 2.0 + i as f64], ""))
        .collect();
    let p = draw("", &[space("surface3DChart", front, &rows)]);
    assert!(count(&p, ALL, inked) > 10_000);
}

#[test]
fn the_legend_names_what_is_there() {
    let legend = |more: &str| {
        let two = series(0, RED, &[4.0, 8.0], "") + &series(1, BLUE, &[5.0, 2.0], "");
        bars(&two)
            + &format!(r#"<c:legend><c:legendPos val="r"/>{more}<c:overlay val="0"/></c:legend>"#)
    };
    let p = draw(
        "",
        &[
            legend(""),
            legend(r#"<c:legendEntry><c:idx val="0"/><c:delete val="1"/></c:legendEntry>"#),
        ],
    );
    // The signs stand at the right end of each chart.
    assert!(count(&p, (400, 0, 480, 540), red) > 10);
    assert!(count(&p, (400, 0, 480, 540), blue) > 10);
    assert_eq!(count(&p, (880, 0, 960, 540), red), 0);
    assert!(count(&p, (880, 0, 960, 540), blue) > 10);
}

#[test]
fn hostile_charts_end_in_time_and_in_their_frame() {
    let start = Instant::now();
    let wild = [0.0, -1.0e308, 1.0e308, 1.0e-308, f64::MAX];
    let one = series(0, RED, &wild, "");
    let many: String = (0..300).map(|i| series(i, RED, &[1.0; 300], "")).collect();
    let view = r#"<c:rotX val="99999"/><c:hPercent val="0"/><c:rotY val="-7"/><c:depthPercent val="99999999"/><c:perspective val="-5"/>"#;
    let trend = r#"<c:trendline><c:trendlineType val="poly"/><c:order val="200"/><c:forward val="1e300"/><c:dispRSqr val="1"/><c:dispEq val="1"/></c:trendline><c:trendline><c:trendlineType val="movingAvg"/><c:period val="0"/></c:trendline><c:errBars><c:errBarType val="both"/><c:errValType val="percentage"/><c:val val="1e300"/></c:errBars>"#;
    let grouped = |s: &str| {
        format!(r#"<c:barDir val="col"/><c:grouping val="standard"/>{s}<c:gapWidth val="99999"/>"#)
    };
    let bubble = |scale: &str| {
        chart(&format!(
            r#"<c:bubbleChart><c:ser><c:idx val="0"/>{}{}{}</c:ser><c:bubbleScale val="{scale}"/>{IDS}</c:bubbleChart>{}"#,
            numbers("xVal", &wild),
            numbers("yVal", &wild),
            numbers("bubbleSize", &wild),
            axes("valAx", "")
        ))
    };
    for c in [
        space("bar3DChart", view, &grouped(&one)),
        space("bar3DChart", view, &grouped(&many)),
        space("surface3DChart", view, &many),
        space("pie3DChart", view, &one),
        space("area3DChart", view, &grouped(&one)),
        bars(&series(0, RED, &wild, trend)),
        bars(&series(0, RED, &[1.0, 2.0, 4.0], trend)),
        bubble("1e300"),
        bubble("-1"),
        bubble("NaN"),
        chart(&format!(
            r#"<c:ofPieChart><c:ofPieType val="bar"/>{many}<c:splitType val="val"/><c:splitPos val="1e300"/><c:secondPieSize val="0"/></c:ofPieChart>"#
        )),
    ] {
        let p = draw("", &[c]);
        assert_eq!((p.width, p.height), (960, 540));
    }
    // Far more than it takes, also without optimisation on a busy computer.
    assert!(start.elapsed() < Duration::from_secs(240));
}

/// A shape at 100, 100 of 400 by 200 points.
fn shape(props: &str, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="77" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{props}</p:spPr><p:txBody>{body}</p:txBody></p:sp>"#
    )
}

const EMPTY: &str = "<a:bodyPr/><a:p/>";
const INSIDE: (usize, usize, usize, usize) = (100, 100, 500, 300);

#[test]
fn patterns_cover_as_much_as_they_say() {
    for (name, least, most) in [
        ("pct5", 0.02, 0.10),
        ("pct50", 0.45, 0.55),
        ("pct90", 0.85, 0.98),
        ("horz", 0.05, 0.45),
        ("lgCheck", 0.45, 0.55),
        ("unheard", 0.0, 1.0),
    ] {
        let fill = format!(
            r#"<a:pattFill prst="{name}"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#
        );
        let p = draw(&shape(&fill, EMPTY), &[]);
        let total: f64 = (100..300)
            .flat_map(|y| (100..500).map(move |x| (x, y)))
            .map(|(x, y)| 1.0 - f64::from(at(&p, x, y)[1]) / 255.0)
            .sum();
        let share = total / 80_000.0;
        assert!((least..=most).contains(&share), "{name}: {share}");
    }
}

#[test]
fn bent_text_follows_its_form() {
    let text = |warp: &str| {
        shape(
            "",
            &format!(
                r#"<a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"><a:prstTxWarp prst="{warp}"><a:avLst/></a:prstTxWarp></a:bodyPr><a:p><a:r><a:rPr lang="en-US" sz="2000">{RED}</a:rPr><a:t>HHHHHHHHHH</a:t></a:r></a:p>"#
            ),
        )
    };
    // How high the letters reach in a column.
    let top =
        |p: &Picture, x: usize| (90..310).find(|y| count(p, (x, *y, x + 40, y + 1), reddish) > 0);
    let plain = draw(&text("textPlain"), &[]);
    let up = draw(&text("textTriangle"), &[]);
    // Plain text fills its box, a triangle has its tip in the middle.
    assert!(top(&plain, 100).unwrap() < 106 && top(&plain, 460).unwrap() < 106);
    assert!(top(&up, 280).unwrap() < 110);
    assert!(top(&up, 100).unwrap() > 150 && top(&up, 460).unwrap() > 150);
    let none = draw(&text("textNoShape"), &[]);
    assert!(count(&none, INSIDE, reddish) * 4 < count(&plain, INSIDE, reddish));
}

#[test]
fn letters_may_be_filled_like_shapes() {
    let fill = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#;
    let body = format!(
        r#"<a:bodyPr lIns="0" rIns="0" wrap="none"><a:prstTxWarp prst="textPlain"><a:avLst/></a:prstTxWarp></a:bodyPr><a:p><a:r><a:rPr lang="en-US" sz="9600">{fill}</a:rPr><a:t>HHHH</a:t></a:r></a:p>"#
    );
    let p = draw(&shape("", &body), &[]);
    assert!(count(&p, (100, 100, 180, 300), red) > 500);
    assert!(count(&p, (420, 100, 500, 300), blue) > 500);
}

#[test]
fn a_table_is_styled_by_the_number_of_its_style() {
    let cell = r#"<a:tc><a:txBody><a:bodyPr/><a:p/></a:txBody><a:tcPr/></a:tc>"#;
    let row = format!(r#"<a:tr h="635000">{cell}{cell}</a:tr>"#);
    let table = |id: &str| {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="78" name="t"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="1905000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{id}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="2540000"/><a:gridCol w="2540000"/></a:tblGrid>{row}{row}{row}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        )
    };
    // Medium Style 2 - Accent 1 is not in the file, only its number.
    let p = draw(&table("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"), &[]);
    let [head, odd, even] = [125, 175, 225].map(|y| at(&p, 200, y));
    assert!(head != odd && odd != even && inked(odd) && inked(even));
    // No Style, No Grid.
    let p = draw(&table("{2D5ABB26-0587-4C30-8999-92F81FD0307C}"), &[]);
    assert!(!inked(at(&p, 200, 125)) && !inked(at(&p, 200, 175)));
    // A number nobody knows does no harm.
    draw(&table("{00000000-0000-0000-0000-000000000000}"), &[]);
}

/// A group of the whole slide with effects.
fn group(effects: &str, inner: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="80" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/><a:chOff x="0" y="0"/><a:chExt cx="12192000" cy="6858000"/></a:xfrm><a:effectLst>{effects}</a:effectLst></p:grpSpPr>{inner}</p:grpSp>"#
    )
}

/// A hard shadow 30 points below.
const BELOW: &str =
    r#"<a:outerShdw dist="381000" dir="5400000"><a:srgbClr val="0000FF"/></a:outerShdw>"#;

#[test]
fn what_is_in_a_group_keeps_its_own_effects() {
    let flat = format!("{RED}<a:effectLst>{BELOW}</a:effectLst>");
    let deep = format!(
        r#"{RED}<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="flat" dir="t"/></a:scene3d><a:sp3d extrusionH="127000"/>"#
    );
    let mirror = r#"<a:reflection stA="100000" endA="100000" endPos="100000" dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/>"#;
    // The shadow of the shape is there, and the mirror image has none.
    let p = draw(&group(mirror, &shape(&flat, EMPTY)), &[]);
    assert!(red(at(&p, 300, 290)) && blue(at(&p, 300, 320)));
    assert_eq!(count(&p, (0, 335, 960, 540), blue), 0);
    // What stands in space gets no shadow from the group, what is flat does.
    let p = draw(&group(BELOW, &shape(RED, EMPTY)), &[]);
    assert!(blue(at(&p, 300, 320)));
    let p = draw(&group(BELOW, &shape(&deep, EMPTY)), &[]);
    assert!(reddish(at(&p, 300, 200)) && !inked(at(&p, 300, 320)));
    // Groups within groups within groups, and then some.
    let mut nest = shape(&flat, EMPTY);
    for _ in 0..8 {
        nest = group(BELOW, &nest);
    }
    let start = Instant::now();
    let p = draw(&nest, &[]);
    assert!(red(at(&p, 300, 290)) && blue(at(&p, 300, 320)));
    assert!(p.notes.iter().any(|n| n.contains("in several others")));
    assert!(start.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_circle_with_soft_edges_stays_round() {
    let circle = shape(
        &format!(r#"{RED}<a:effectLst><a:softEdge rad="317500"/></a:effectLst>"#),
        EMPTY,
    )
    .replace(r#"prst="rect""#, r#"prst="ellipse""#)
    .replace("5080000", "2540000");
    let p = draw(&circle, &[]);
    // Half covered at the same distance in every direction.
    let reach = |dx: f64, dy: f64| {
        (0..110u16)
            .find(|r| {
                let r = f64::from(*r);
                at(&p, (200.0 + dx * r) as usize, (200.0 + dy * r) as usize)[1] > 127
            })
            .unwrap()
    };
    let (level, slant) = (reach(1.0, 0.0), reach(0.7, 0.7));
    assert!((70..80).contains(&level), "{level}");
    assert!(level.abs_diff(slant) <= 2, "{level} {slant}");
}

#[test]
fn clear_things_hide_more_from_the_side() {
    let block = |lon: u32| {
        let props = format!(
            r#"<a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="{}" rev="0"/></a:camera><a:lightRig rig="flat" dir="t"/></a:scene3d><a:sp3d prstMaterial="clear"/>"#,
            lon * 60_000
        );
        at(&draw(&shape(&props, EMPTY), &[]), 300, 200)[0]
    };
    // Measured in PowerPoint: 231, 115 for a square turned by 60 degrees.
    let [ahead, turned] = [block(0), block(60)];
    assert!((228..=232).contains(&ahead), "{ahead}");
    assert!((112..=120).contains(&turned), "{turned}");
}

#[test]
fn left_is_left_also_for_text_read_from_the_right() {
    // As PowerPoint draws it: the side is said, whatever the direction.
    let one = |props: &str| {
        let shapes = format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="40" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr {props}/><a:r><a:rPr lang="he-IL" sz="3200">{RED}</a:rPr><a:t>שלום</a:t></a:r></a:p></p:txBody></p:sp>"#
        );
        let p = draw(&shapes, &[]);
        let left = count(&p, (0, 0, 320, 100), red);
        let middle = count(&p, (320, 0, 640, 100), red);
        let right = count(&p, (640, 0, 960, 100), red);
        (left > 0, middle > 0, right > 0)
    };
    for (props, side) in [
        (r#"rtl="1""#, (true, false, false)),
        (r#"algn="l" rtl="1""#, (true, false, false)),
        (r#"algn="ctr" rtl="1""#, (false, true, false)),
        (r#"algn="r" rtl="1""#, (false, false, true)),
        (r#"algn="just" rtl="1""#, (false, false, true)),
    ] {
        assert_eq!(one(props), side, "{props}");
    }
}

const R: &str = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A picture at 100, 100 of 400 by 200 points.
fn picture(id: &str, props: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="79" name="p"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip {R} r:embed="{id}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{props}</p:spPr></p:pic>"#
    )
}

/// Red letters.
fn run(size: u32, more: &str, words: &str) -> String {
    format!(
        r#"<a:r><a:rPr lang="en-US" sz="{}"{more}>{RED}</a:rPr><a:t>{words}</a:t></a:r>"#,
        size * 100
    )
}

#[test]
fn lines_without_width_do_no_harm() {
    let start = Instant::now();
    let wide = r#" spc="1e308""#;
    for wrap in ["none", "square"] {
        for inner in [
            format!(r#"<a:pPr rtl="1"/>{}"#, run(18, "", "   ")),
            format!(r#"<a:pPr rtl="1"/>{}"#, run(18, "", "שלום \t")),
            run(18, "", "שלום\t  "),
            format!(r#"<a:pPr rtl="1"/>{}"#, run(18, wide, &"word ".repeat(60))),
            run(18, r#" spc="-1e308""#, &"word ".repeat(60)),
        ] {
            let body = format!(
                r#"<a:bodyPr wrap="{wrap}"/><a:p>{}</a:p><a:p>{inner}</a:p>"#,
                run(18, "", "abc")
            );
            let p = draw(&shape("", &body), &[]);
            assert!(count(&p, ALL, reddish) > 20);
        }
    }
    assert!(start.elapsed() < Duration::from_secs(120));
}

#[test]
fn filters_and_shadows_of_huge_size_do_no_harm() {
    let svg = |size: f64, scale: f64| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="100" height="100"><filter id="f"><feConvolveMatrix order="3" kernelMatrix="1 1 1 1 1 1 1 1 1"/></filter><g transform="scale({scale})"><rect width="{0}" height="{0}" fill="red" filter="url(#f)"/></g></svg>"#,
            size / scale
        )
    };
    for data in [svg(1e-20, 1.0), svg(100.0, 1e20)] {
        draw_with(&[], 960, |pkg| {
            let id = lay_in(pkg, SLIDE, "/ppt/media/own.svg", data.into_bytes());
            picture(&id, "")
        });
    }
    // Shadows that are blown up with the group they lie in.
    let shadow = r#"<a:effectLst><a:outerShdw blurRad="50800" dist="9e18" dir="2700000" sx="110000" sy="2000000000"><a:srgbClr val="0000FF"/></a:outerShdw></a:effectLst>"#;
    let tiny = group("", &shape(&format!("{RED}{shadow}"), EMPTY)).replace(
        r#"<a:chExt cx="12192000" cy="6858000"/>"#,
        r#"<a:chExt cx="4e-30" cy="4e-30"/>"#,
    );
    draw(&tiny, &[]);
    let p = draw(&shape(&format!("{RED}{shadow}"), EMPTY), &[]);
    assert!(red(at(&p, 300, 200)));
}

fn ink(traces: &str, side: f64) -> Vec<u8> {
    format!(
        r##"<i:ink xmlns:i="http://www.w3.org/2003/InkML"><i:definitions><i:brush xml:id="b"><i:brushProperty name="width" value="{side}" units="cm"/><i:brushProperty name="height" value="{side}" units="cm"/><i:brushProperty name="color" value="#FF0000"/></i:brush></i:definitions>{traces}</i:ink>"##
    )
    .into_bytes()
}

#[test]
fn much_ink_has_an_end() {
    let place = r#"<p14:xfrm xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></p14:xfrm>"#;
    let drawn = |data: Vec<u8>, times: usize| {
        draw_with(&[], 960, |pkg| {
            let id = lay_in(pkg, SLIDE, "/ppt/ink/ink1.xml", data);
            format!(r#"<p:contentPart {R} r:id="{id}">{place}</p:contentPart>"#).repeat(times)
        })
    };
    let line = r##"<i:trace brushRef="#b">0 0,4000 2000</i:trace>"##;
    let p = drawn(ink(line, 0.2), 1);
    assert!(count(&p, INSIDE, red) > 500, "{:?}", p.notes);
    // The same ink again and again is read once; huge brushes are cut.
    let start = Instant::now();
    let dash = r##"<i:trace brushRef="#b">9 9,40 40</i:trace>"##;
    let many = ink(&(line.to_owned() + &dash.repeat(20_000)), 0.05);
    let p = drawn(many, 100);
    assert!(
        count(&p, INSIDE, reddish) > 100,
        "{:?} {:?}",
        p.notes,
        start.elapsed()
    );
    drawn(ink(line, 1e300), 5);
    drawn(
        ink(
            r##"<i:trace brushRef="#b">1e300 -1e300,0 1e308,5 5</i:trace>"##,
            1e-300,
        ),
        5,
    );
    assert!(start.elapsed() < Duration::from_secs(240));
}

#[test]
fn letters_far_outside_cost_what_is_seen() {
    let glow =
        r#"<a:effectLst><a:glow rad="63500"><a:srgbClr val="0000FF"/></a:glow></a:effectLst>"#;
    let body = format!(
        r#"<a:bodyPr wrap="none" anchor="ctr"/><a:p><a:pPr algn="ctr"/>{}</a:p>"#,
        run(4000, "", "MMMM").replace("</a:rPr>", &format!("{glow}</a:rPr>"))
    );
    let start = Instant::now();
    let p = draw(&shape("", &body), &[]);
    assert_eq!((p.width, p.height), (960, 540));
    assert!(start.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_picture_with_gaps_shows_its_fill() {
    // The left half is blue, the right one is clear.
    let half = draw_png(40, 20, |x, _| {
        if x < 20 {
            [0, 0, 255, 255]
        } else {
            [0, 0, 0, 0]
        }
    });
    let drawn = |props: &str| {
        draw_with(&[], 960, |pkg| {
            let id = lay_in(pkg, SLIDE, "/ppt/media/own.png", half.clone());
            picture(&id, props)
        })
    };
    let p = drawn("");
    assert!(blue(at(&p, 200, 200)) && !inked(at(&p, 400, 200)));
    let p = drawn(RED);
    assert!(blue(at(&p, 200, 200)) && red(at(&p, 400, 200)));
    // Also in the mirror and in space.
    let mirror = r#"<a:effectLst><a:reflection stA="100000" endA="100000" endPos="50000" dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/></a:effectLst>"#;
    let p = drawn(&format!("{RED}{mirror}"));
    assert!(blue(at(&p, 200, 200)) && red(at(&p, 400, 200)));
    assert!(blue(at(&p, 200, 330)) && red(at(&p, 400, 330)));
    let deep = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="flat" dir="t"/></a:scene3d><a:sp3d><a:bevelT w="63500" h="63500"/></a:sp3d>"#;
    let p = drawn(&format!("{RED}{deep}"));
    let (left, right) = (at(&p, 200, 200), at(&p, 400, 200));
    assert!(left[2] > 150 && left[0] < 90, "{left:?}");
    assert!(reddish(right), "{right:?}");
}

#[test]
fn the_largest_pictures_are_whole() {
    let all = shape(RED, EMPTY)
        .replace(r#"x="1270000" y="1270000""#, r#"x="0" y="0""#)
        .replace(
            r#"cx="5080000" cy="2540000""#,
            r#"cx="12192000" cy="6858000""#,
        );
    let p = draw_with(&[], 8000, |_| all);
    assert_eq!((p.width, p.height), (8000, 4500));
    for (x, y) in [(5, 5), (7990, 5), (4000, 2250), (5, 4490), (7990, 4490)] {
        assert!(red(at(&p, x, y)), "{x} {y}");
    }
    assert!(p.notes.is_empty(), "{:?}", p.notes);
}

/// A table of two rows at 100, 100. The cells hold their text and what is
/// said of them.
fn table(props: &str, wide: [u32; 2], cells: [(&str, &str); 4]) -> String {
    let cell = |(words, more): (&str, &str)| {
        let text = if words.is_empty() {
            String::new()
        } else {
            run(18, "", words)
        };
        // Attributes come first, then what is within.
        let (attrs, inner) = more.split_once('|').unwrap_or((more, ""));
        format!(
            r#"<a:tc><a:txBody><a:bodyPr/><a:p>{text}</a:p></a:txBody><a:tcPr {attrs}>{inner}</a:tcPr></a:tc>"#
        )
    };
    let [a, b, c, d] = cells.map(cell);
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="78" name="t"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="1270000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr {props}/><a:tblGrid><a:gridCol w="{}"/><a:gridCol w="{}"/></a:tblGrid><a:tr h="635000">{a}{b}</a:tr><a:tr h="635000">{c}{d}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        wide[0] * 12700,
        wide[1] * 12700,
    )
}

#[test]
fn upright_words_leave_the_rows_as_they_are() {
    let fill = format!("|{BLUE}");
    let below = |words: &str, attrs: &str| {
        let t = table(
            "",
            [60, 340],
            [(words, attrs), ("", ""), ("", &fill), ("", &fill)],
        );
        let p = draw(&t, &[]);
        (100..540).find(|y| blue(at(&p, 130, *y))).unwrap()
    };
    let words = "Words that go on and on";
    assert!((150..=151).contains(&below("", "")));
    assert!((150..=151).contains(&below(words, r#"vert="vert270""#)));
    // The same words across the cell need more lines than there is room.
    assert!(below(words, "") > 170);
}

#[test]
fn a_table_read_from_the_right_begins_there() {
    let fill = format!("|{BLUE}");
    let line = format!(r#"|<a:lnR w="50800">{RED}</a:lnR>"#);
    let t = |props| {
        draw(
            &table(
                props,
                [100, 300],
                [("", &fill), ("", ""), ("", &line), ("", "")],
            ),
            &[],
        )
    };
    let p = t("");
    assert!(blue(at(&p, 110, 125)) && blue(at(&p, 190, 125)) && !inked(at(&p, 300, 125)));
    assert!(red(at(&p, 200, 175)));
    // The first column is the last one; its right line is now at its left.
    let p = t(r#"rtl="1""#);
    assert!(blue(at(&p, 410, 125)) && blue(at(&p, 490, 125)) && !inked(at(&p, 300, 125)));
    let reds = |x: usize| count(&p, (x - 3, 160, x + 3, 190), red);
    assert!(reds(400) > 0 && reds(497) == 0);
}

#[test]
fn signs_of_lists_and_sums_need_fonts_too() {
    let sum = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:nary><m:naryPr><m:chr m:val="∮"/></m:naryPr><m:e/></m:nary></m:oMath></a14:m>"#;
    let body = format!(
        r#"<a:bodyPr/><a:p><a:pPr><a:buFont typeface="Arial"/><a:buChar char="✓"/></a:pPr>{0}</a:p><a:p><a:pPr><a:buAutoNum type="circleNumDbPlain"/></a:pPr>{0}</a:p><a:p>{sum}</a:p>"#,
        run(18, "", "a")
    );
    let file = file_with(&[], |_| shape("", &body));
    let needs = kheru_view::font_needs(&file, &kheru_view::Limits::default()).unwrap();
    for sign in ['✓', '①', '⑳', '∮'] {
        assert!(needs.letters.contains(&sign), "{sign}");
    }
}

/// Bars over dates.
fn dated(days: &[f64], values: &[f64], axis: &str) -> String {
    let cat = numbers("cat", days);
    let plot = bars(&(series(0, RED, values, &cat) + r#"<c:gapWidth val="0"/>"#));
    plot.replace("catAx", "dateAx")
        .replace("</c:dateAx>", &format!("{axis}</c:dateAx>"))
}

/// Where the red bars are, from left to right: start and end of each.
fn blocks(p: &Picture) -> Vec<(usize, usize)> {
    let mut all = Vec::new();
    let mut open = None;
    for x in 0..p.width {
        let here = count(p, (x, 0, x + 1, p.height), red) > 5;
        match (here, open) {
            (true, None) => open = Some(x),
            (false, Some(from)) => {
                all.push((from, x));
                open = None;
            }
            _ => {}
        }
    }
    all.extend(open.map(|from| (from, p.width)));
    all
}

#[test]
fn days_without_a_value_keep_their_place() {
    let unit = |u: &str| format!(r#"<c:baseTimeUnit val="{u}"/>"#);
    // The 1st, 2nd and 10th of a month; the order in the file does not
    // matter.
    let p = draw(
        "",
        &[dated(
            &[46_032.0, 46_023.0, 46_024.0],
            &[3.0; 3],
            &unit("days"),
        )],
    );
    let found = blocks(&p);
    let [a, b] = found[..] else {
        panic!("{found:?}")
    };
    let day = (b.1 - a.0) as f64 / 10.0;
    assert!(((a.1 - a.0) as f64 - 2.0 * day).abs() < 4.0, "{found:?}");
    assert!(((b.0 - a.1) as f64 - 7.0 * day).abs() < 8.0, "{found:?}");
    // January, February and June by months, found by itself.
    let months = [46_023.0, 46_054.0, 46_174.0];
    for axis in [unit("months"), String::new()] {
        let found = blocks(&draw("", &[dated(&months, &[3.0; 3], &axis)]));
        let [a, b] = found[..] else {
            panic!("{found:?}")
        };
        let month = (b.1 - a.0) as f64 / 6.0;
        assert!(((b.0 - a.1) as f64 - 3.0 * month).abs() < 8.0, "{found:?}");
    }
    // Dates that are none, or thousands of years, do no harm.
    for days in [
        vec![f64::MAX, -1.0, 1e300],
        vec![1.0, 2_900_000.0, 5.0],
        vec![0.0; 3],
    ] {
        for axis in [
            unit("days"),
            unit("years"),
            r#"<c:majorUnit val="1e300"/><c:majorTimeUnit val="days"/>"#.to_owned(),
        ] {
            draw("", &[dated(&days, &[1.0, 2.0, 3.0], &axis)]);
        }
    }
}

#[test]
fn a_chart_may_have_a_picture_behind_it() {
    let plain = bars(&series(0, RED, &[4.0, 8.0], ""));
    let file = |pkg: &mut Package| {
        let part = "/ppt/charts/chart1.xml";
        let id = lay_in(
            pkg,
            part,
            "/ppt/media/own.png",
            solid_png(8, 8, [0, 0, 255, 255]),
        );
        let xml = text(pkg, part).replace(
            "</c:chartSpace>",
            &format!(r#"<c:spPr><a:blipFill><a:blip {R} r:embed="{id}"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></c:spPr></c:chartSpace>"#),
        );
        pkg.get_mut(part).unwrap().data = xml.into_bytes();
        String::new()
    };
    let p = draw_with(&[plain], 960, file);
    assert!(count(&p, ALL, blue) > 100_000, "{:?}", p.notes);
    assert!(count(&p, ALL, red) > 10_000);
}

#[test]
fn names_of_several_levels_stand_below_each_other() {
    let pt = |i: usize, v: &str| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#);
    let level = |all: &[(usize, &str)]| {
        let all: String = all.iter().map(|(i, v)| pt(*i, v)).collect();
        format!("<c:lvl>{all}</c:lvl>")
    };
    let chart = |levels: &str| {
        let cat = format!(
            r#"<c:cat><c:multiLvlStrRef><c:f>S!A1</c:f><c:multiLvlStrCache><c:ptCount val="4"/>{levels}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat>"#
        );
        bars(&series(0, RED, &[4.0; 4], &cat)).replacen(
            r#"<c:delete val="1"/>"#,
            r#"<c:delete val="0"/>"#,
            1,
        )
    };
    let quarters = level(&[(0, "Q1"), (1, "Q2"), (2, "Q1"), (3, "Q2")]);
    let years = level(&[(0, "2025"), (2, "2026")]);
    let p = draw(
        "",
        &[chart(&quarters), chart(&format!("{quarters}{years}"))],
    );
    // The bars make room for the second line.
    let low = |x0, x1| {
        (0..540)
            .rev()
            .find(|y| count(&p, (x0, *y, x1, y + 1), red) > 60)
            .unwrap()
    };
    let (one, two) = (low(0, 480), low(480, 960));
    assert!(one > two + 10, "{one} {two}");
    // The names of a year stand in the middle of its quarters.
    let words = |x0: usize, x1: usize| count(&p, (x0, two + 30, x1, 540), inked);
    assert!(words(560, 640) > 20 && words(800, 880) > 20);
}

#[test]
fn a_straight_trend_bends_on_a_scale_of_powers() {
    let trend = format!(
        r#"<c:trendline><c:spPr><a:ln w="38100">{BLUE}</a:ln></c:spPr><c:trendlineType val="linear"/></c:trendline>"#
    );
    let ser = series(0, RED, &[1.0, 334.0, 667.0, 1000.0], &trend);
    let line = |scaling: &str| {
        chart(&format!(
            r#"<c:lineChart><c:grouping val="standard"/>{ser}{IDS}</c:lineChart>{}"#,
            axes("catAx", "").replace(
                r#"<c:axId val="2"/><c:scaling>"#,
                &format!(r#"<c:axId val="2"/><c:scaling>{scaling}"#)
            )
        ))
    };
    let p = draw("", &[line(""), line(r#"<c:logBase val="10"/>"#)]);
    let middle = |x0: usize, x1: usize| {
        let seen = |x: usize| (0..540).find(|y| blue(at(&p, x, *y)));
        let all: Vec<usize> = (x0..x1).filter(|x| seen(*x).is_some()).collect();
        let (a, b) = (all[2], all[all.len() - 3]);
        let [a, m, b] = [a, usize::midpoint(a, b), b].map(|x| seen(x).unwrap() as f64);
        // How far the middle lies above the straight line, as a share.
        ((a + b) / 2.0 - m) / (a - b)
    };
    let (even, powers) = (middle(0, 480), middle(480, 960));
    assert!(even.abs() < 0.03, "{even}");
    assert!(powers > 0.25, "{powers}");
}

#[test]
fn very_many_points_are_drawn_or_named() {
    let line = |n: usize| {
        let values: Vec<f64> = (0..n).map(|i| if i < 12_000 { 1.0 } else { 9.0 }).collect();
        chart(&format!(
            r#"<c:lineChart><c:grouping val="standard"/>{}{IDS}</c:lineChart>{}"#,
            series(0, RED, &values, ""),
            axes("catAx", "")
        ))
    };
    let p = draw("", &[line(15_000)]);
    // The last fifth is at the top.
    assert!(count(&p, (800, 0, 960, 200), red) > 100);
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    let p = draw("", &[line(200_005)]);
    assert!(p.notes.iter().any(|n| n.contains("too many points")));
}

#[test]
fn blurred_and_tinted_shapes() {
    let with = |effects: &str| {
        draw(
            &shape(&format!("{RED}<a:effectLst>{effects}</a:effectLst>"), EMPTY),
            &[],
        )
    };
    let p = with(r#"<a:blur rad="254000" grow="1"/>"#);
    // The edge has become soft, on both sides of where it was.
    let [out, edge, inner] = [92, 100, 108].map(|x| at(&p, x, 200)[1]);
    assert!(out > edge && edge > inner && out < 255 && inner > 0);
    assert!(red(at(&p, 300, 200)));
    let over = |blend: &str| {
        let p = with(&format!(
            r#"<a:fillOverlay blend="{blend}">{BLUE}</a:fillOverlay>"#
        ));
        assert!(!inked(at(&p, 50, 200)));
        at(&p, 300, 200)
    };
    // Measured in PowerPoint: what is light stays light.
    assert_eq!(over("over"), [255, 0, 0]);
    assert_eq!(over("mult"), [0, 0, 0]);
    assert_eq!(over("screen"), [255, 0, 255]);
}

#[test]
fn effects_may_work_on_each_other() {
    let net = |steps: &str, body: &str| {
        let props = format!(
            r#"{RED}<a:ln w="50800"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln><a:effectDag name="">{steps}</a:effectDag>"#
        );
        draw(&shape(&props, body), &[])
    };
    let of = |what: &str, steps: &str| {
        format!(r#"<a:cont type="tree" name=""><a:effect ref="{what}"/>{steps}</a:cont>"#)
    };
    let shadow = |angle: u32, color: &str| {
        format!(
            r#"<a:outerShdw dist="254000" dir="{}" algn="ctr"><a:srgbClr val="{color}"/></a:outerShdw>"#,
            angle * 60_000
        )
    };
    let own = r#"<a:effect ref="fillLine"/>"#;
    let black = |c: [u8; 3]| c == [0; 3];
    // Like a stamp: a shadow on either side and the shape on top.
    let stamp =
        of("fillLine", &shadow(180, "00FF00")) + &of("fillLine", &shadow(0, "0000FF")) + own;
    let p = net(&stamp, EMPTY);
    assert_eq!(at(&p, 88, 200), [0, 255, 0]);
    assert!(red(at(&p, 300, 200)) && blue(at(&p, 512, 200)) && black(at(&p, 100, 200)));
    // The order decides what lies on top; alone, a shadow is all there is.
    let words = format!("<a:bodyPr/><a:p>{}</a:p>", run(40, "", "HHHH"));
    let p = net(&(own.to_owned() + &shadow(0, "0000FF")), &words);
    assert!(red(at(&p, 110, 280)) && blue(at(&p, 300, 280)));
    assert!(count(&p, (125, 105, 400, 160), red) > 300);
    let p = net(&shadow(0, "0000FF"), EMPTY);
    assert!(!inked(at(&p, 110, 200)) && blue(at(&p, 300, 200)));
    // Parts of the shape, and what is moved, pressed, weakened and cut.
    let p = net(&of("fill", ""), EMPTY);
    assert!(red(at(&p, 101, 200)) && !inked(at(&p, 99, 200)));
    let p = net(&of("line", ""), EMPTY);
    assert!(black(at(&p, 99, 200)) && !inked(at(&p, 300, 200)));
    let moved = r#"<a:relOff tx="50000" ty="0"/>"#;
    let p = net(&of("fill", moved), EMPTY);
    assert!(!inked(at(&p, 295, 200)) && red(at(&p, 310, 200)) && red(at(&p, 690, 200)));
    let p = net(&of("fill", r#"<a:xfrm sx="50000" sy="50000"/>"#), EMPTY);
    assert!(red(at(&p, 290, 190)) && !inked(at(&p, 310, 190)) && !inked(at(&p, 290, 210)));
    let p = net(&of("fill", r#"<a:alphaModFix amt="50000"/>"#), EMPTY);
    assert!(at(&p, 300, 200)[1].abs_diff(127) < 4);
    let half = of("fill", moved);
    let p = net(
        &of("fill", &format!("<a:alphaMod>{half}</a:alphaMod>")),
        EMPTY,
    );
    assert!(!inked(at(&p, 290, 200)) && red(at(&p, 310, 200)) && !inked(at(&p, 510, 200)));
    for (by, out, inner) in [("254000", true, true), ("-254000", false, false)] {
        let p = net(
            &of("fill", &format!(r#"<a:alphaOutset rad="{by}"/>"#)),
            EMPTY,
        );
        assert_eq!(
            (inked(at(&p, 88, 200)), inked(at(&p, 108, 200))),
            (out, inner)
        );
        assert!(red(at(&p, 300, 200)));
    }
    // A chain is called again by its name.
    let named = of("fill", moved).replace(r#"name="""#, r#"name="A""#);
    let p = net(
        &of("fill", "").replace(
            "</a:cont>",
            &format!(
                r#"{named}<a:effect ref="A"/>{}</a:cont>"#,
                shadow(0, "0000FF")
            ),
        ),
        EMPTY,
    );
    assert!(!inked(at(&p, 315, 200)) && blue(at(&p, 330, 200)));
    // A group is what lies in it and has no fill.
    let inner = shape(RED, EMPTY);
    for (what, seen) in [("children", true), ("fillLine", true), ("fill", false)] {
        let g = group("", &inner).replace(
            "<a:effectLst></a:effectLst>",
            &format!("<a:effectDag>{}</a:effectDag>", of(what, "")),
        );
        assert_eq!(red(at(&draw(&g, &[]), 300, 200)), seen, "{what}");
    }
    // Letters get the grey shadow of old, as PowerPoint gives them.
    let letters = |steps: &str| {
        let net = format!("<a:effectDag>{steps}</a:effectDag></a:rPr>");
        let text = run(60, "", "HHHH").replace("</a:rPr>", &net);
        let p = draw(&shape("", &format!("<a:bodyPr/><a:p>{text}</a:p>")), &[]);
        let grey = |c: [u8; 3]| c[0] < 190 && c[0] == c[1] && c[1] == c[2];
        (count(&p, INSIDE, red) > 1000, count(&p, INSIDE, grey) > 50)
    };
    assert_eq!(letters(&stamp), (true, true));
    assert_eq!(letters(&shadow(0, "0000FF")), (true, false));
}

#[test]
fn nets_of_effects_have_an_end() {
    let start = Instant::now();
    let net = |steps: &str| {
        draw(
            &shape(&format!("{RED}<a:effectDag>{steps}</a:effectDag>"), EMPTY),
            &[],
        )
    };
    let mut deep = r#"<a:blur rad="999999999"/>"#.to_owned();
    for i in 0..40 {
        deep = format!(
            r#"<a:cont name="{i}">{deep}{deep2}</a:cont>"#,
            deep2 = r#"<a:effect ref="0"/><a:alphaOutset rad="99999999"/>"#
        );
    }
    let p = net(&deep);
    assert!(p.notes.iter().any(|n| n.contains("very deep")));
    let p = net(&r#"<a:cont type="tree"><a:alphaOutset rad="9999999"/><a:relOff tx="-99999999999" ty="1e300"/></a:cont><a:xfrm sx="0" sy="1e300" kx="5400000" tx="1e300"/><a:outerShdw dist="1e300" sx="99999999"/>"#.repeat(60));
    assert!(p.notes.iter().any(|n| n.contains("very many effects")));
    let p = net("<a:unheard/>");
    assert!(p.notes.iter().any(|n| n.contains("rare kind")));
    assert!(start.elapsed() < Duration::from_secs(120));
}

#[test]
fn pictures_mark_lists() {
    let body = |id: &str| {
        format!(
            r#"<a:bodyPr lIns="0" tIns="0"/><a:p><a:pPr marL="635000" indent="-635000"><a:buSzPct val="100000"/><a:buBlip><a:blip {R} r:embed="{id}"/></a:buBlip></a:pPr>{}</a:p>"#,
            run(36, "", "item")
        )
    };
    let p = draw_with(&[], 960, |pkg| {
        let id = lay_in(
            pkg,
            SLIDE,
            "/ppt/media/own.png",
            solid_png(8, 8, [0, 0, 255, 255]),
        );
        shape("", &body(&id))
    });
    assert!(count(&p, (100, 100, 150, 160), blue) > 200);
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    let p = draw(&shape("", &body("rId999")), &[]);
    assert!(p.notes.iter().any(|n| n.contains("shown as a dot")));
}

#[test]
fn exchanged_colours_leave_no_rim() {
    // A red block on white, made much larger: blue and white do not mix.
    let small = draw_png(8, 4, |x, _| match x {
        0..3 => [255, 255, 255, 255],
        3..6 => [255, 0, 0, 255],
        _ => [0, 200, 0, 0],
    });
    let drawn = |change: &str| {
        draw_with(&[], 960, |pkg| {
            let id = lay_in(pkg, SLIDE, "/ppt/media/own.png", small.clone());
            picture(&id, "").replace(
                &format!(r#"r:embed="{id}"/>"#),
                &format!(r#"r:embed="{id}">{change}</a:blip>"#),
            )
        })
    };
    let p = drawn(
        r#"<a:clrChange><a:clrFrom><a:srgbClr val="FFFFFF"/></a:clrFrom><a:clrTo><a:srgbClr val="0000FF"/></a:clrTo></a:clrChange>"#,
    );
    assert!(blue(at(&p, 150, 200)) && red(at(&p, 320, 200)));
    assert_eq!(count(&p, (102, 102, 360, 298), |c| c[1] > 20), 0);
    // As PowerPoint does it: turned around it is black where it was clear,
    // and an opacity goes for what was clear as well.
    let p = drawn("<a:alphaInv/>");
    assert!(!inked(at(&p, 320, 200)) && at(&p, 480, 200) == [0, 0, 0]);
    let p = drawn(r#"<a:alphaRepl a="50000"/>"#);
    assert!(at(&p, 480, 200)[0].abs_diff(127) < 3 && at(&p, 320, 200)[0] > 250);
}
