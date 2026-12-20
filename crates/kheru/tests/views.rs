//! What slides look like that hold things Kheru does not write itself:
//! charts of all kinds, patterns, table styles and bent text of other
//! programs. The files are put together here, drawn, and looked at pixel by
//! pixel; what PowerPoint makes of them was compared by eye.

mod common;

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, Limits, render};
use kheru_view::Picture;

const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
const BLUE: &str = r#"<a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>"#;

/// Draws a slide of 960 by 540 with these shapes and charts. The charts fill
/// the slide one after the other, in halves from left to right.
fn draw(shapes: &str, charts: &[String]) -> Picture {
    let json = r#"{"kheru": 1, "slides": [{"layout": "blank", "title": "T"}]}"#;
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let mut pkg = sound(&out.pptx);
    let name = "/ppt/slides/slide1.xml";
    let mut more = shapes.to_owned();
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
    let slide = text(&pkg, name).replace("</p:spTree>", &format!("{more}</p:spTree>"));
    pkg.get_mut(name).unwrap().data = slide.into_bytes();
    let options = kheru_view::Options {
        width: 960,
        slides: Vec::new(),
    };
    let limits = kheru_view::Limits::default();
    let mut all = kheru_view::draw(&pkg.write().unwrap(), &options, &limits).unwrap();
    all.remove(0)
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
