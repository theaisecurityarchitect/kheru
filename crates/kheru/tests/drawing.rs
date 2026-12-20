//! Drawings: outlines of the author's own, polygons, groups, and lines
//! that stay attached to what they join.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};

fn make(json: &str) -> (Vec<String>, Vec<Problem>) {
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let slides = (1..)
        .map(|n| format!("/ppt/slides/slide{n}.xml"))
        .take_while(|name| pkg.contains(name))
        .map(|name| text(&pkg, &name))
        .collect();
    (slides, out.warnings)
}

fn problems(json: &str) -> Vec<Problem> {
    check(json.as_bytes(), &Assets::new(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

/// A slide with a title and these free elements.
fn slide(elements: &str) -> String {
    format!(
        r#"{{"kheru": 1, "slides": [{{"layout": "title_only", "title": "T", "elements": [{elements}]}}]}}"#
    )
}

/// The value of an attribute after a marker.
fn after<'a>(xml: &'a str, marker: &str, attr: &str) -> &'a str {
    let rest = &xml[xml
        .find(marker)
        .unwrap_or_else(|| panic!("no {marker} in {xml}"))..];
    let rest = &rest[rest.find(&format!("{attr}=\"")).unwrap() + attr.len() + 2..];
    &rest[..rest.find('"').unwrap()]
}

/// One shape of a slide, by its name: from its opening tag to its end.
fn shape<'a>(xml: &'a str, name: &str) -> &'a str {
    let at = xml
        .find(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no {name}"));
    let start = [
        "<p:sp>",
        "<p:cxnSp>",
        "<p:grpSp>",
        "<p:pic>",
        "<p:graphicFrame>",
    ]
    .iter()
    .filter_map(|tag| xml[..at].rfind(tag))
    .max()
    .unwrap();
    let tag = &xml[start + 1..start + xml[start..].find('>').unwrap()];
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    // A group may hold groups: its end is the one that closes it.
    let (mut depth, mut pos) = (0usize, start);
    loop {
        let next_close = xml[pos..].find(&close).unwrap() + pos;
        match xml[pos..next_close].find(&open) {
            Some(o) => {
                depth += 1;
                pos += o + open.len();
            }
            None => {
                depth -= 1;
                pos = next_close + close.len();
                if depth == 0 {
                    return &xml[start..pos];
                }
            }
        }
    }
}

/// The frame of a shape in points: x, y, width, height.
fn frame(shape: &str) -> [f64; 4] {
    let n = |marker: &str, attr: &str| after(shape, marker, attr).parse::<f64>().unwrap() / 12700.0;
    [
        n("<a:off ", "x"),
        n("<a:off ", "y"),
        n("<a:ext ", "cx"),
        n("<a:ext ", "cy"),
    ]
}

#[test]
fn an_outline_is_drawn_from_steps_or_from_a_path() {
    let (slides, warnings) = make(&slide(
        r##"{"type": "curve", "path": "M 100 300 L 300 300 L 300 400 Z", "fill": "accent2", "name": "Wedge"},
            {"type": "curve", "name": "Wave", "path": [
                {"move": [100, 200]}, {"quad": [200, 200], "control": [150, 150]},
                {"quad": [100, 0], "control": "auto", "relative": true}]},
            {"type": "curve", "name": "Icon", "view": [24, 24], "x": 500, "y": 200, "width": 96,
             "fill": "accent3", "alt": "A star",
             "path": "M12 2l3.1 6.3L22 9.3l-5 4.9 1.2 6.9L12 17.8l-6.2 3.2L7 14.1 2 9.3l6.9-1z"},
            {"type": "curve", "name": "Arc", "path": "M 700 300 a 40 40 0 1 0 40 40"}"##,
    ));
    assert_eq!(warnings, Vec::new());
    let xml = &slides[0];

    // Without a place the numbers are points of the slide: the outline
    // lies where its points are.
    let wedge = shape(xml, "Wedge");
    assert_eq!(frame(wedge), [100.0, 300.0, 200.0, 100.0]);
    assert!(
        wedge.contains(r#"<a:path w="2540000" h="1270000">"#),
        "{wedge}"
    );
    assert!(
        wedge.contains(
            r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="2540000" y="0"/></a:lnTo><a:lnTo><a:pt x="2540000" y="1270000"/></a:lnTo><a:close/>"#
        ),
        "{wedge}"
    );
    // A line can be attached to the middle of each side.
    assert_eq!(wedge.matches("<a:cxn ").count(), 4);
    // What is filled has no line unless one is asked for.
    assert!(wedge.contains("<a:ln><a:noFill/></a:ln>"), "{wedge}");

    // A curve without a fill is a line. Each quadratic step is one curve,
    // and the second one goes on without a corner: down as far as the
    // first went up.
    let wave = shape(xml, "Wave");
    assert_eq!(wave.matches("<a:cubicBezTo>").count(), 2);
    assert!(
        wave.contains("<a:noFill/>") && wave.contains(r#"<a:ln w="19050""#),
        "{wave}"
    );
    let [x, y, w, h] = frame(wave);
    assert_eq!([x, w], [100.0, 200.0]);
    assert!(
        (y - 175.0).abs() < 0.01 && (h - 50.0).abs() < 0.01,
        "{y} {h}"
    );

    // With a view and a width the outline is brought to that size, and
    // keeps its proportions.
    let icon = shape(xml, "Icon");
    assert_eq!(frame(icon), [500.0, 200.0, 96.0, 96.0]);
    assert!(icon.contains(r#"descr="A star""#) && !icon.contains("adec:"));
    // Without a description an outline without words is decoration.
    assert!(wedge.contains("adec:decorative"));

    // An arc of a circle becomes curves; three quarters of a circle of 40
    // reach 80 across.
    let arc = shape(xml, "Arc");
    assert_eq!(arc.matches("<a:cubicBezTo>").count(), 3);
    let [_, _, w, h] = frame(arc);
    assert!(
        (w - 80.0).abs() < 0.01 && (h - 80.0).abs() < 0.01,
        "{w} {h}"
    );
}

#[test]
fn a_polygon_has_points_or_equal_sides() {
    let (slides, warnings) = make(&slide(
        r##"{"type": "polygon", "name": "Four", "points": [[100, 200], [300, 220], [280, 300], [80, 280]], "content": "Words"},
            {"type": "polygon", "name": "Six", "sides": 6, "x": 500, "y": 200, "width": 120},
            {"type": "polygon", "name": "Wide", "sides": 4, "x": 700, "y": 200, "width": 200, "height": 50, "fill": "none", "stroke": "text"}"##,
    ));
    assert_eq!(warnings, Vec::new());
    let xml = &slides[0];
    let four = shape(xml, "Four");
    assert_eq!(frame(four), [80.0, 200.0, 220.0, 100.0]);
    assert_eq!(four.matches("<a:lnTo>").count(), 3);
    assert!(four.contains("<a:close/>") && four.contains("<a:t>Words</a:t>"));
    // Filled with the colour of the theme, like a shape.
    assert!(four.contains(r#"<a:schemeClr val="accent1"/>"#), "{four}");
    assert!(!four.contains("adec:"));

    // Six equal sides, standing on one of them: as wide as asked for, and
    // as high as a hexagon of that width is.
    let six = shape(xml, "Six");
    let [x, y, w, h] = frame(six);
    assert_eq!([x, y, w], [500.0, 200.0, 120.0]);
    assert!((h - 120.0 * 3f64.sqrt() / 2.0).abs() < 0.01, "{h}");
    assert_eq!(six.matches("<a:lnTo>").count(), 5);
    // With a width and a height it is stretched.
    assert_eq!(frame(shape(xml, "Wide")), [700.0, 200.0, 200.0, 50.0]);
}

#[test]
fn a_drawing_among_the_content_takes_the_room_it_needs() {
    let (slides, warnings) = make(
        r##"{"kheru": 1, "slides": [{"title": "T", "content": [
            "Above",
            {"type": "curve", "name": "Mark", "view": [100, 50], "width": 200, "path": "M 0 0 L 100 50", "alt": "A stroke"},
            "Below"]}]}"##,
    );
    assert_eq!(warnings, Vec::new());
    let mark = shape(&slides[0], "Mark");
    let [x, _, w, h] = frame(mark);
    assert_eq!([w, h], [200.0, 100.0]);
    // In the middle of the column, between the two texts.
    assert!(x > 300.0, "{x}");
    let at = |words: &str| slides[0].find(words).unwrap();
    assert!(at("Above") < at("name=\"Mark\"") && at("name=\"Mark\"") < at("Below"));
}

#[test]
fn what_is_wrong_with_a_drawing_is_said() {
    for (element, path, says) in [
        (
            r#"{"type": "curve", "path": "M 0 0 X 5 5"}"#,
            "/path",
            "not a path command",
        ),
        (
            r#"{"type": "curve", "path": "L 5 5"}"#,
            "/path",
            "the command M",
        ),
        (
            r#"{"type": "curve", "path": "M 0 0 L 1e9 5"}"#,
            "/path",
            "too large",
        ),
        (
            r#"{"type": "curve", "path": [{"line": [1, 2], "move": [0, 0]}]}"#,
            "/path/0",
            "exactly one",
        ),
        (
            r#"{"type": "curve", "path": [{"move": [0, 0]}, {"line": [1, 2], "control": [0, 0]}]}"#,
            "/path/1",
            "not known in a line step",
        ),
        (
            r#"{"type": "curve", "path": [{"move": [0, 1e9]}]}"#,
            "/path/0/move/1",
            "too large",
        ),
        (r#"{"type": "curve", "path": "M 5 5"}"#, "", "draws nothing"),
        (r#"{"type": "curve"}"#, "", "path"),
        (
            r#"{"type": "curve", "path": "M 0 0 L 5 5", "view": [24]}"#,
            "/view",
            "width and height",
        ),
        (
            r#"{"type": "curve", "path": "M 0 0 L 5 5", "view": [0, 24]}"#,
            "/view",
            "width and height",
        ),
        (
            r#"{"type": "polygon", "sides": 2, "x": 0, "y": 0}"#,
            "/sides",
            "3 to 100",
        ),
        (
            r#"{"type": "polygon", "points": [[0, 0], [1]]}"#,
            "/points/1",
            "a point as [x, y]",
        ),
        (r#"{"type": "polygon", "points": []}"#, "", "needs"),
        (
            r#"{"type": "polygon", "points": [[0, 0], [9, 9]]}"#,
            "/points",
            "three corners",
        ),
        (
            r#"{"type": "polygon", "points": [[0, 0], [9, 9], [9, 0]], "sides": 3}"#,
            "",
            "either",
        ),
        (
            r#"{"type": "curve", "path": "M 5 5 L 5 5"}"#,
            "",
            "draws nothing",
        ),
        (
            r#"{"type": "curve", "path": "M 0 0 L 300 0", "view": [24, 24]}"#,
            "",
            "far beyond its",
        ),
        (
            r#"{"type": "curve", "path": "M 0 0 l 90000 0 l 90000 0"}"#,
            "",
            "too far",
        ),
        (
            r#"{"type": "line", "from": [0, 0], "to": [1]}"#,
            "/to",
            "a point [x, y] or the name",
        ),
        (
            r#"{"type": "line", "from": {"side": "left"}, "to": [1, 1]}"#,
            "/from",
            "names its element",
        ),
        (
            r#"{"type": "line", "from": {"shape": "A", "sid": "left"}, "to": [1, 1]}"#,
            "/from",
            "\"sid\" is not known",
        ),
        (
            r#"{"type": "line", "from": [0, 0], "to": [9, 9], "route": "zigzag"}"#,
            "/route",
            "is not known here",
        ),
    ] {
        let found = problems(&slide(element));
        assert!(
            found.iter().any(
                |p| p.path == format!("/slides/0/elements/0{path}") && p.message.contains(says)
            ),
            "{element}: {found:?}"
        );
    }
    // An outline has a limit.
    let many: String = (0..5001).map(|i| format!("L {i} {} ", i % 7)).collect();
    let found = problems(&slide(&format!(
        r#"{{"type": "curve", "path": "M 0 0 {many}"}}"#
    )));
    assert!(
        found[0].message.contains("at most 5000 pieces"),
        "{found:?}"
    );
    let many: Vec<String> = (0..5001)
        .map(|i| format!(r#"{{"line": [{i}, 1]}}"#))
        .collect();
    let found = problems(&slide(&format!(
        r#"{{"type": "curve", "path": [{}]}}"#,
        many.join(",")
    )));
    assert!(
        found[0].message.contains("at most 5000 pieces"),
        "{found:?}"
    );
}

#[test]
fn lines_are_attached_to_the_elements_they_name() {
    let (slides, warnings) = make(&slide(
        r##"{"type": "line", "name": "First", "from": "Start", "to": "Check", "end": "triangle"},
            {"type": "shape", "shape": "rounded", "name": "Start", "content": "Start", "x": 80, "y": 160, "width": 140, "height": 60},
            {"type": "shape", "shape": "diamond", "name": "Check", "content": "Fits?", "x": 380, "y": 150, "width": 140, "height": 80},
            {"type": "shape", "shape": "ellipse", "name": "Done", "content": "Done", "x": 700, "y": 160, "width": 140, "height": 60},
            {"type": "shape", "name": "Again", "content": "Again", "x": 380, "y": 360, "width": 140, "height": 60},
            {"type": "line", "name": "Down", "from": "Check", "to": "Again", "route": "elbow"},
            {"type": "line", "name": "Back", "from": {"shape": "Again", "side": "left"}, "to": {"shape": "Start", "side": "bottom"}, "route": "elbow"},
            {"type": "line", "name": "Bow", "from": {"shape": "Again", "side": "right"}, "to": {"shape": "Done", "side": "bottom"}, "route": "curved",
             "alt": "Or straight to the end"},
            {"type": "line", "name": "Loose", "from": [600, 420], "to": "Done"}"##,
    ));
    assert_eq!(warnings, Vec::new());
    let xml = &slides[0];
    let id = |name: &str| after(shape(xml, name), "<p:cNvPr ", "id").to_owned();
    let ends = |name: &str| {
        let line = shape(xml, name);
        let end = |tag: &str| {
            line.contains(tag).then(|| {
                (
                    after(line, tag, "id").to_owned(),
                    after(line, tag, "idx").to_owned(),
                )
            })
        };
        (end("<a:stCxn "), end("<a:endCxn "))
    };
    let at = |shape: &str, point: &str| Some((id(shape), point.to_owned()));

    // The line stands before the shapes it joins and still finds them: from
    // the right of the first to the left of the second.
    let first = shape(xml, "First");
    assert_eq!(ends("First"), (at("Start", "3"), at("Check", "1")));
    assert_eq!(frame(first), [220.0, 190.0, 160.0, 0.0]);
    assert!(first.contains(r#"prst="straightConnector1""#) && first.contains(r#"type="triangle""#));

    // Downwards with corners: the connector is turned by a quarter, its box
    // as wide as the way is long.
    let down = shape(xml, "Down");
    assert_eq!(ends("Down"), (at("Check", "2"), at("Again", "0")));
    assert!(down.contains(r#"<a:xfrm rot="5400000">"#), "{down}");
    assert!(down.contains(r#"prst="bentConnector3""#));
    assert_eq!(frame(down), [385.0, 295.0, 130.0, 0.0]);

    // From the left side to a bottom: one corner.
    let back = shape(xml, "Back");
    assert_eq!(ends("Back"), (at("Again", "1"), at("Start", "2")));
    assert!(back.contains(r#"prst="bentConnector2""#) && back.contains(r#"flipH="1" flipV="1""#));
    assert_eq!(frame(back), [150.0, 220.0, 230.0, 170.0]);

    // An ellipse counts its points otherwise: its bottom is the fifth.
    let bow = shape(xml, "Bow");
    assert_eq!(ends("Bow"), (at("Again", "3"), at("Done", "4")));
    assert!(bow.contains(r#"prst="curvedConnector2""#));
    // A line that is described is not decoration.
    assert!(bow.contains(r#"descr="Or straight to the end""#) && !bow.contains("adec:"));
    assert!(first.contains("adec:decorative"));

    // One end free, the other attached: to the side that faces the point.
    assert_eq!(ends("Loose"), (None, at("Done", "4")));
    assert_eq!(frame(shape(xml, "Loose")), [600.0, 220.0, 170.0, 200.0]);

    // Every shape has a number of its own.
    let mut ids: Vec<&str> = xml
        .split("<p:cNvPr id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

#[test]
fn a_line_takes_a_side_that_has_a_point_to_hold_on_to() {
    // Below, an arrow to the right has its point at the corner of its head;
    // no point of a gear was found that stays with its handles.
    let (slides, warnings) = make(&slide(
        r##"{"type": "shape", "shape": "arrow_right", "name": "Arrow", "x": 300, "y": 150, "width": 200, "height": 80},
            {"type": "shape", "name": "Below", "x": 420, "y": 400, "width": 100, "height": 50},
            {"type": "line", "name": "Up", "from": "Below", "to": "Arrow"},
            {"type": "shape", "shape": "gear6", "name": "Gear", "x": 700, "y": 150, "width": 100, "height": 100},
            {"type": "line", "name": "Forced", "from": "Below", "to": {"shape": "Gear", "side": "left"}},
            {"type": "table", "name": "Grid", "header": [["a", "b"]], "rows": [["1", "2"]], "x": 60, "y": 400, "width": 200},
            {"type": "line", "name": "ToGrid", "from": "Below", "to": "Grid"}"##,
    ));
    let xml = &slides[0];
    let up = shape(xml, "Up");
    assert_eq!(after(up, "<a:endCxn ", "idx"), "2");
    assert_eq!(frame(up), [460.0, 230.0, 10.0, 170.0]);
    // Where a side has no point, the line is drawn to it all the same, and
    // that it does not hold is said.
    let forced = shape(xml, "Forced");
    assert!(
        forced.contains("<a:stCxn ") && !forced.contains("<a:endCxn "),
        "{forced}"
    );
    assert!(!shape(xml, "ToGrid").contains("<a:endCxn "));
    let said: Vec<(&str, bool)> = warnings
        .iter()
        .map(|w| (w.path.as_str(), w.message.contains("is not attached to it")))
        .collect();
    assert_eq!(
        said,
        [
            ("/slides/0/elements/4", true),
            ("/slides/0/elements/6", true)
        ]
    );
}

#[test]
fn a_line_to_nowhere_is_refused() {
    let found = problems(&slide(
        r##"{"type": "shape", "name": "Start", "x": 80, "y": 160, "width": 140, "height": 60},
            {"type": "line", "name": "Rule", "from": [0, 300], "to": [100, 300]},
            {"type": "group", "name": "Pair", "elements": [{"type": "shape", "x": 400, "y": 300, "width": 50, "height": 50}]},
            {"type": "line", "from": "Start", "to": "Stat"},
            {"type": "line", "from": "Start", "to": "Rule"},
            {"type": "line", "from": "Pair", "to": "Start"}"##,
    ));
    let said: Vec<(&str, &str, Option<&str>)> = found
        .iter()
        .map(|p| (p.path.as_str(), p.message.as_str(), p.hint.as_deref()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "/slides/0/elements/3/to",
                "no element of the slide is named \"Stat\"",
                Some("did you mean \"Start\"?")
            ),
            (
                "/slides/0/elements/4/to",
                "\"Rule\" is a line or a group; a line ends at a single element",
                None
            ),
            (
                "/slides/0/elements/5/from",
                "\"Pair\" is a line or a group; a line ends at a single element",
                None
            ),
        ]
    );
    // Two elements of one name: the line goes to the first, and says so.
    let (slides, warnings) = make(&slide(
        r##"{"type": "shape", "name": "Box", "x": 80, "y": 160, "width": 100, "height": 60},
            {"type": "shape", "name": "Box", "x": 80, "y": 360, "width": 100, "height": 60},
            {"type": "shape", "name": "Far", "x": 500, "y": 160, "width": 100, "height": 60},
            {"type": "line", "name": "L", "from": "Far", "to": "Box"}"##,
    ));
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0]
            .message
            .contains("several elements are named \"Box\"")
    );
    assert_eq!(frame(shape(&slides[0], "L")), [180.0, 190.0, 320.0, 0.0]);
}

#[test]
fn a_group_holds_its_elements_together() {
    let (slides, warnings) = make(&slide(
        r##"{"type": "group", "name": "Legend", "alt": "A legend with two entries", "elements": [
              {"type": "shape", "name": "Back", "x": 80, "y": 160, "width": 300, "height": 140, "fill": "surface"},
              {"type": "shape", "shape": "ellipse", "x": 100, "y": 180, "width": 30, "height": 30},
              {"type": "text", "content": "Plan", "x": 145, "y": 180, "width": 200, "height": 30},
              {"type": "group", "name": "Inner", "elements": [
                {"type": "shape", "name": "A", "content": "A", "x": 500, "y": 170, "width": 80, "height": 50},
                {"type": "shape", "name": "B", "content": "B", "x": 700, "y": 330, "width": 80, "height": 50},
                {"type": "line", "name": "Join", "from": "A", "to": "B", "route": "elbow"}]}]},
            {"type": "line", "name": "Outside", "from": "Back", "to": "A"}"##,
    ));
    // What lies on top of each other inside a group is meant to.
    assert_eq!(warnings, Vec::new());
    let xml = &slides[0];
    let legend = shape(xml, "Legend");
    assert!(
        legend.starts_with("<p:grpSp>") && legend.contains(r#"descr="A legend with two entries""#)
    );
    // The group is as large as what it holds, and its own measure is the
    // slide's: nothing is moved or scaled.
    assert!(
        legend.contains(
            r#"<p:grpSpPr><a:xfrm><a:off x="1016000" y="2032000"/><a:ext cx="8890000" cy="2794000"/><a:chOff x="1016000" y="2032000"/><a:chExt cx="8890000" cy="2794000"/></a:xfrm></p:grpSpPr>"#
        ),
        "{legend}"
    );
    // A group inside the group, with its line attached inside it.
    let inner = shape(legend, "Inner");
    assert!(inner.starts_with("<p:grpSp>"));
    assert_eq!(frame(inner), [500.0, 170.0, 280.0, 210.0]);
    let join = shape(inner, "Join");
    assert_eq!(
        after(join, "<a:stCxn ", "id"),
        after(shape(inner, "A"), "<p:cNvPr ", "id")
    );
    // A line outside reaches a shape inside.
    let outside = &xml[xml.find("name=\"Outside\"").unwrap()..];
    assert_eq!(
        after(outside, "<a:endCxn ", "id"),
        after(shape(inner, "A"), "<p:cNvPr ", "id")
    );
    assert!(!legend.contains("name=\"Outside\""));
    // Numbers are not given twice, also not in groups.
    let mut ids: Vec<&str> = xml
        .split("<p:cNvPr id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

#[test]
fn what_a_group_cannot_hold_is_said() {
    let found = problems(&slide(
        r##"{"type": "group", "elements": [
              {"type": "table", "rows": [["a"]], "x": 10, "y": 100, "width": 100},
              {"type": "shape", "x": 300, "y": 300, "width": 50, "height": 50}]}"##,
    ));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "/slides/0/elements/0/elements/0");
    assert_eq!(found[0].message, "a table cannot be part of a group");

    let (slides, warnings) = make(&slide(
        r##"{"type": "group", "elements": []},
            {"type": "group", "elements": [{"type": "shape", "content": "No place"}]}"##,
    ));
    let said: Vec<(&str, &str)> = warnings
        .iter()
        .map(|w| (w.path.as_str(), w.message.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("/slides/0/elements/0", "the group is empty"),
            (
                "/slides/0/elements/1/elements/0",
                "the element has no position and was placed in the middle of the slide"
            )
        ]
    );
    assert_eq!(slides[0].matches("<p:grpSp>").count(), 1);

    // Groups in groups have an end, and so has the number of shapes.
    let mut deep = r#"{"type": "shape", "x": 300, "y": 300, "width": 50, "height": 50}"#.to_owned();
    for _ in 0..9 {
        deep = format!(r#"{{"type": "group", "elements": [{deep}]}}"#);
    }
    let found = problems(&slide(&deep));
    assert!(
        found.iter().any(|p| p.message.contains("at most 8 deep")),
        "{found:?}"
    );
    let many: Vec<String> = (0..30)
        .map(|i| {
            format!(
                r#"{{"type": "shape", "x": {}, "y": 300, "width": 10, "height": 10}}"#,
                20 + i * 20
            )
        })
        .collect();
    let json = slide(&format!(
        r#"{{"type": "group", "elements": [{}]}}"#,
        many.join(",")
    ));
    let limits = Limits {
        max_shapes_per_slide: 20,
        ..Limits::default()
    };
    let err = render(json.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert!(
        err.problems
            .iter()
            .any(|p| p.message.contains("20 is the most")),
        "{err}"
    );
}

/// The start and the end of a connector on the slide, read from the file:
/// mirrored and turned as PowerPoint does it.
fn way(line: &str) -> [(i64, i64); 2] {
    let [x, y, w, h] = frame(line);
    let head = &line[line.find("<a:xfrm").unwrap()..];
    let head = &head[..head.find('>').unwrap()];
    let sign = |attr: &str| if head.contains(attr) { -1.0 } else { 1.0 };
    let quarter = head.contains("rot=\"5400000\"");
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    [-1.0, 1.0].map(|k| {
        let (u, v) = (k * sign("flipH") * w / 2.0, k * sign("flipV") * h / 2.0);
        let (u, v) = if quarter { (-v, u) } else { (u, v) };
        ((cx + u).round() as i64, (cy + v).round() as i64)
    })
}

#[test]
fn a_line_finds_the_side_of_a_turned_element() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "shape", "name": "A", "x": 100, "y": 300, "width": 100, "height": 60, "rotate": 180},
            {"type": "shape", "name": "Q", "x": 300, "y": 160, "width": 100, "height": 60, "rotate": 90},
            {"type": "shape", "name": "B", "x": 600, "y": 300, "width": 100, "height": 60},
            {"type": "line", "name": "L", "from": "A", "to": "B"},
            {"type": "line", "name": "M", "from": "Q", "to": "B", "route": "elbow"}"#,
    ));
    assert_eq!(warnings, Vec::new());
    // Upside down, the left side of the shape is the one on the right.
    let l = shape(&slides[0], "L");
    assert_eq!(after(l, "<a:stCxn ", "idx"), "1");
    assert_eq!(way(l), [(200, 330), (600, 330)]);
    // On its side, the top looks to the right, and the line leaves level.
    let m = shape(&slides[0], "M");
    assert_eq!(after(m, "<a:stCxn ", "idx"), "0");
    assert_eq!(way(m)[0], (380, 190));
    assert!(!m.contains("rot="));
}

#[test]
fn a_line_goes_round_or_says_that_it_cannot() {
    let two = |line: &str| {
        make(&slide(&format!(
            r#"{{"type": "shape", "name": "A", "x": 100, "y": 300, "width": 100, "height": 60}},
               {{"type": "shape", "name": "B", "x": 600, "y": 300, "width": 100, "height": 60}},
               {{"type": "line", "name": "L", {line}}}"#
        )))
    };
    // From top to top: up, across and down again.
    let (slides, warnings) = two(
        r#""from": {"shape": "A", "side": "top"}, "to": {"shape": "B", "side": "top"}, "route": "elbow""#,
    );
    assert_eq!(warnings, Vec::new());
    let l = shape(&slides[0], "L");
    // The way up is 24 points, the box one point high.
    assert!(
        l.contains(r#"<a:gd name="adj1" fmla="val -2400000"/>"#),
        "{l}"
    );
    assert_eq!(way(l)[0], (150, 300));
    for line in [
        r#""from": {"shape": "A", "side": "left"}, "to": {"shape": "B", "side": "right"}, "route": "elbow""#,
        r#""from": {"shape": "A", "side": "left"}, "to": "B""#,
    ] {
        let (_, warnings) = two(line);
        assert!(
            warnings.iter().any(|w| w.message.contains("runs through")),
            "{line}: {warnings:?}"
        );
    }
    let found = problems(&slide(
        r#"{"type": "shape", "name": "A", "x": 100, "y": 300, "width": 100, "height": 60},
            {"type": "line", "from": "A", "to": "A"}"#,
    ));
    assert!(found[0].message.contains("two different"), "{found:?}");
}

#[test]
fn a_line_ends_on_the_outline_not_on_its_box() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "polygon", "name": "P", "points": [[600, 400], [700, 400], [650, 300]]},
            {"type": "line", "name": "L", "from": {"shape": "P", "side": "right"}, "to": [900, 350]}"#,
    ));
    assert_eq!(warnings, Vec::new());
    // Half way up, the side of the triangle is a quarter of the width in.
    assert_eq!(way(shape(&slides[0], "L")), [(675, 350), (900, 350)]);
    assert!(shape(&slides[0], "P").contains(r#"<a:gd name="sx3" fmla="*/ w 75000 100000"/>"#));
}

#[test]
fn a_name_stands_for_the_first_element_that_a_line_can_join() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "group", "name": "A", "elements": [{"type": "shape", "x": 60, "y": 200, "width": 50, "height": 50}]},
            {"type": "shape", "name": "A", "x": 300, "y": 200, "width": 50, "height": 50},
            {"type": "line", "name": "L", "from": "A", "to": [600, 225]},
            {"type": "line", "from": "A", "to": [600, 425]},
            {"type": "cards", "name": "C", "x": 60, "y": 400, "width": 300, "height": 100, "items": [{"title": "a"}, {"title": "b"}]},
            {"type": "line", "from": "C", "to": [600, 450]}"#,
    ));
    assert_eq!(way(shape(&slides[0], "L"))[0], (350, 225));
    let said = |words: &str| {
        warnings
            .iter()
            .filter(|w| w.message.contains(words))
            .count()
    };
    // Said once, not for every line.
    assert_eq!(said("several elements are named"), 1, "{warnings:?}");
    assert_eq!(said("made of several shapes"), 1, "{warnings:?}");
}

#[test]
fn a_group_is_as_large_as_what_is_seen_of_it() {
    let (slides, _) = make(&slide(
        r#"{"type": "group", "name": "G", "elements": [
            {"type": "line", "from": [400, 100], "to": [300, 300], "route": "elbow"}]},
           {"type": "group", "name": "H", "elements": [
            {"type": "shape", "x": 500, "y": 200, "width": 100, "height": 50, "rotate": 90}]}"#,
    ));
    assert_eq!(frame(shape(&slides[0], "G")), [300.0, 100.0, 100.0, 200.0]);
    assert_eq!(frame(shape(&slides[0], "H")), [525.0, 175.0, 50.0, 100.0]);
}

#[test]
fn a_curve_is_seen_on_a_dark_slide_and_keeps_its_proportions_on_the_grid() {
    let (slides, _) = make(
        r#"{"kheru": 1, "slides": [{"layout": "section", "title": "T", "elements": [
            {"type": "curve", "name": "C", "path": "M 100 100 L 300 200"},
            {"type": "line", "name": "L", "from": [100, 300], "to": [300, 300]}]},
          {"title": "U", "elements": [
            {"type": "curve", "name": "I", "view": [24, 24], "area": [1, 1, 6, 6], "path": "M 0 0 L 24 24"}]}]}"#,
    );
    let ink = |name: &str| {
        let s = shape(&slides[0], name);
        let line = &s[s.find("<a:ln ").unwrap()..];
        line[line.find("<a:solidFill>").unwrap()..line.find("</a:solidFill>").unwrap()].to_owned()
    };
    assert_eq!(ink("C"), ink("L"));
    let [_, _, w, h] = frame(shape(&slides[1], "I"));
    assert!((w - h).abs() < 0.01 && w > 200.0, "{w} {h}");
}

#[test]
fn outlines_and_the_search_for_names_stay_within_their_limits() {
    let arcs = "a 5 5 0 1 1 1 0 ".repeat(1200);
    let one = format!(r#"{{"type": "curve", "path": "M 100 100 {arcs}"}}"#);
    let limits = Limits {
        max_outline_pieces: 10_000,
        ..Limits::default()
    };
    let deck = slide(&[one.as_str(); 4].join(","));
    let found = check(deck.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert!(
        found
            .problems
            .iter()
            .any(|p| p.message.contains("more than 10000 pieces")),
        "{found}"
    );

    // Hundreds of long names that match nothing.
    let name = |i: usize| format!("{}{i:04}", "x".repeat(110));
    let many: Vec<String> = (0..600)
        .flat_map(|i| {
            [
                format!(
                    r#"{{"type": "shape", "name": "{}", "x": 9, "y": 9, "width": 9, "height": 9}}"#,
                    name(i)
                ),
                format!(
                    r#"{{"type": "line", "from": "{}", "to": "{}"}}"#,
                    name(i + 2000),
                    name(i + 4000)
                ),
            ]
        })
        .collect();
    let start = std::time::Instant::now();
    assert!(!problems(&slide(&many.join(","))).is_empty());
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn a_chart_in_a_group_may_be_grouped() {
    let chart = r#"{"type": "chart", "name": "C", "kind": "column", "x": 100, "y": 160, "width": 260, "height": 200, "categories": ["a"], "series": [{"name": "s", "values": [1]}], "alt": "One"}"#;
    let (slides, _) = make(&slide(&format!(
        r#"{{"type": "group", "elements": [{chart}]}}"#
    )));
    assert!(!shape(&slides[0], "C").contains("noGrp"));
    let (slides, _) = make(&slide(chart));
    assert!(shape(&slides[0], "C").contains("noGrp"));
}

#[test]
fn the_handles_of_a_shape_can_be_set() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "shape", "shape": "arrow_right", "name": "A", "x": 100, "y": 100, "width": 100, "height": 60, "adjust": [null, 1.2]},
            {"type": "shape", "shape": "blockArc", "name": "B", "x": 300, "y": 100, "width": 100, "height": 100, "adjust": [200, 340, 0.1]},
            {"type": "shape", "shape": "star", "name": "S", "x": 500, "y": 100, "width": 100, "height": 100, "adjust": 0.4}"#,
    ));
    assert_eq!(warnings, Vec::new());
    let a = shape(&slides[0], "A");
    // The one that stays is named as well: PowerPoint wants all of them.
    assert!(
        a.contains(r#"<a:gd name="adj1" fmla="val 50000"/><a:gd name="adj2" fmla="val 120000"/>"#)
    );
    let b = shape(&slides[0], "B");
    for part in [
        r#""adj1" fmla="val 12000000""#,
        r#""adj2" fmla="val 20400000""#,
        r#""adj3" fmla="val 10000""#,
    ] {
        assert!(b.contains(part), "{b}");
    }
    assert!(shape(&slides[0], "S").contains(
        r#"<a:gd name="adj" fmla="val 40000"/><a:gd name="hf" fmla="val 105146"/><a:gd name="vf" fmla="val 110557"/>"#
    ));
}

#[test]
fn handles_a_shape_does_not_have_are_told() {
    for (shape, adjust, said) in [
        ("heart", "[0.5]", "has no handles"),
        ("arrow_right", "[0.5, 0.5, 0.5]", "has 2 handles"),
        ("star", "[0.5, 0.5]", "has one handle"),
        ("star", "[1e9]", "between -20 and 20"),
        ("pie", "[0, 400]", "between -360 and 360"),
        ("star", "\"much\"", "a number or a list of numbers"),
    ] {
        let text = slide(&format!(
            r#"{{"type": "shape", "shape": "{shape}", "x": 100, "y": 100, "width": 100, "height": 60, "adjust": {adjust}}}"#
        ));
        let errors = problems(&text);
        assert!(
            errors.iter().any(|e| e.message.contains(said)),
            "{shape} {adjust}: {errors:?}"
        );
    }
}

#[test]
fn what_is_mirrored_keeps_its_text_readable() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "shape", "shape": "tag", "name": "H", "content": "a", "x": 100, "y": 300, "width": 100, "height": 60, "flip": "horizontal"},
            {"type": "shape", "shape": "tag", "name": "V", "content": "a", "x": 300, "y": 300, "width": 100, "height": 60, "flip": "vertical", "rotate": 30},
            {"type": "text", "name": "T", "content": "a", "x": 500, "y": 300, "width": 100, "height": 60, "flip": "both"}"#,
    ));
    let h = shape(&slides[0], "H");
    assert!(
        h.contains(r#"<a:xfrm flipH="1">"#) && !h.contains("<a:bodyPr rot="),
        "{h}"
    );
    let v = shape(&slides[0], "V");
    assert!(
        v.contains(r#"<a:xfrm rot="1800000" flipV="1">"#)
            && v.contains(r#"<a:bodyPr rot="10800000""#),
        "{v}"
    );
    assert!(!shape(&slides[0], "T").contains("flip"));
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].message.contains("cannot be mirrored"));
}

#[test]
fn a_line_finds_the_side_of_a_mirrored_element() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "curve", "path": "M0 0 L60 0 L90 30 L60 60 L0 60 Z", "name": "A", "x": 300, "y": 300, "width": 100, "height": 60, "flip": "horizontal"},
            {"type": "shape", "name": "B", "x": 600, "y": 300, "width": 100, "height": 60},
            {"type": "line", "name": "L", "from": "A", "to": "B"}"#,
    ));
    assert_eq!(warnings, Vec::new());
    // Its own left side is on the right now.
    let l = shape(&slides[0], "L");
    assert_eq!(after(l, "<a:stCxn ", "idx"), "1");
    assert_eq!(way(l), [(400, 330), (600, 330)]);
}

#[test]
fn a_group_turns_and_is_mirrored_as_one() {
    let group = |more: &str| {
        make(&slide(&format!(
            r#"{{"type": "group", "name": "G"{more}, "elements": [
                {{"type": "shape", "shape": "tag", "name": "A", "content": "a", "x": 100, "y": 300, "width": 100, "height": 60}},
                {{"type": "shape", "name": "B", "x": 300, "y": 300, "width": 100, "height": 60}},
                {{"type": "line", "name": "L", "from": "A", "to": "B", "route": "elbow"}}]}},
               {{"type": "shape", "name": "Z", "x": 800, "y": 300, "width": 100, "height": 60}},
               {{"type": "line", "name": "M", "from": "Z", "to": "B"}}"#
        )))
    };
    // A quarter: what stood side by side stands one below the other.
    let (slides, warnings) = group(r#", "rotate": 90"#);
    assert_eq!(warnings, Vec::new());
    let a = shape(&slides[0], "A");
    assert!(a.contains(r#"rot="5400000""#), "{a}");
    assert_eq!(way(shape(&slides[0], "L")), [(250, 280), (250, 380)]);
    // A line from outside finds the element where it is now.
    let m = shape(&slides[0], "M");
    assert_eq!(way(m), [(800, 330), (280, 430)]);
    assert_ne!(after(m, "<a:endCxn ", "id"), after(m, "<a:stCxn ", "id"));
    // Mirrored, the first is on the right.
    let (slides, _) = group(r#", "flip": "horizontal""#);
    let a = shape(&slides[0], "A");
    assert!(a.contains(r#"<a:xfrm flipH="1">"#), "{a}");
    assert_eq!(way(shape(&slides[0], "L")), [(300, 330), (200, 330)]);
}

#[test]
fn a_turned_picture_takes_its_caption_along() {
    let (slides, _) = make(&slide(
        r#"{"type": "picture", "name": "P", "src": "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
            "alt": "a", "caption": "c", "x": 100, "y": 100, "width": 100, "height": 120, "rotate": 180}"#,
    ));
    let picture = frame(shape(&slides[0], "P"));
    let at = slides[0].find("name=\"Caption").unwrap();
    let caption = frame(&slides[0][at..]);
    // Upside down, the caption is above the picture.
    assert!(
        caption[1] + caption[3] <= picture[1],
        "{caption:?} {picture:?}"
    );
}

#[test]
fn lines_of_turned_groups_hold_on_to_their_own_elements() {
    let group = |a: &str, b: &str, x: u32, more: &str| {
        format!(
            r#"{{"type": "group", {more}, "elements": [
                {{"type": "shape", "name": "{a}", "x": {x}, "y": 250, "width": 100, "height": 60}},
                {{"type": "shape", "name": "{b}", "x": {}, "y": 250, "width": 100, "height": 60}},
                {{"type": "line", "name": "{a}{b}", "from": "{a}", "to": "{b}"}}]}}"#,
            x + 200
        )
    };
    let (slides, warnings) = make(&slide(&format!(
        "{}, {}",
        group("A", "B", 100, r#""rotate": 10"#),
        group("C", "D", 550, r#""flip": "horizontal""#)
    )));
    assert_eq!(warnings, Vec::new());
    for (a, b) in [("A", "B"), ("C", "D")] {
        let line = shape(&slides[0], &format!("{a}{b}"));
        for (end, name) in [("<a:stCxn ", a), ("<a:endCxn ", b)] {
            let marker = format!("name=\"{name}\"");
            let at = slides[0].find(&marker).unwrap();
            let tag = &slides[0][slides[0][..at].rfind('<').unwrap()..];
            assert_eq!(after(line, end, "id"), after(tag, "<p:cNvPr", "id"));
        }
        // It leaves at the right of the first, which a mirror puts on the
        // left: the shape is mirrored with it.
        assert_eq!(after(line, "<a:stCxn ", "idx"), "3");
    }
    assert!(shape(&slides[0], "C").contains(r#"flipH="1""#));
}

#[test]
fn what_leaves_a_turned_group_starts_where_the_group_is() {
    let (slides, _) = make(&slide(
        r#"{"type": "group", "rotate": 180, "elements": [
                {"type": "shape", "name": "A", "x": 100, "y": 200, "width": 100, "height": 60},
                {"type": "shape", "name": "B", "x": 300, "y": 300, "width": 100, "height": 60},
                {"type": "line", "name": "L", "from": [100, 200], "to": "O"}]},
            {"type": "shape", "name": "O", "x": 700, "y": 330, "width": 100, "height": 60}"#,
    ));
    assert_eq!(way(shape(&slides[0], "L"))[0], (400, 360));
    let (_, warnings) = make(&slide(
        r#"{"type": "group", "rotate": 90, "elements": [
                {"type": "shape", "x": 60, "y": 200, "width": 40, "height": 40},
                {"type": "shape", "x": 860, "y": 200, "width": 40, "height": 40}]}"#,
    ));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.message.contains("turned out of the slide"))
            .count(),
        2,
        "{warnings:?}"
    );
}

#[test]
fn a_group_turns_about_one_point_also_for_lines_that_leave_it() {
    let (slides, _) = make(&slide(
        r#"{"type": "group", "rotate": 180, "elements": [
                {"type": "shape", "name": "A", "x": 300, "y": 200, "width": 80, "height": 50},
                {"type": "shape", "x": 420, "y": 200, "width": 80, "height": 50},
                {"type": "line", "from": [100, 100], "to": "A"},
                {"type": "line", "name": "L", "from": [300, 200], "to": "O"}]},
            {"type": "shape", "name": "O", "x": 800, "y": 400, "width": 80, "height": 50}"#,
    ));
    // The corner of A the line began at lies opposite now.
    let [x, y, w, h] = frame(shape(&slides[0], "A"));
    assert_eq!(
        way(shape(&slides[0], "L"))[0],
        ((x + w) as i64, (y + h) as i64)
    );
}

#[test]
fn text_has_the_room_its_shape_leaves() {
    let words = "Seven words that need three whole lines";
    let of = |name: &str| {
        make(&slide(&format!(
            r#"{{"type": "shape", "shape": "{name}", "x": 100, "y": 200, "width": 180, "height": 90,
                "content": "{words}"}}"#
        )))
        .1
    };
    assert_eq!(of("rect"), Vec::new());
    for name in ["triangle", "diamond", "star"] {
        assert!(
            of(name).iter().any(|w| w.message.contains("of height")),
            "{name}"
        );
    }
}

#[test]
fn the_head_of_an_arrow_to_the_left_lies_before_its_end() {
    for angle in ["340.96", "-19.04"] {
        let (slides, _) = make(&slide(&format!(
            r#"{{"type": "shape", "name": "A", "shape": "leftCircularArrow", "adjust": [0.125, {angle}],
                "x": 100, "y": 100, "width": 200, "height": 200}}"#
        )));
        assert!(shape(&slides[0], "A").contains(r#"<a:gd name="adj2" fmla="val -1142400"/>"#));
    }
}
