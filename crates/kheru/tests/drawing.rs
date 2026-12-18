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
            "/points",
            "pairs",
        ),
        (r#"{"type": "polygon", "points": []}"#, "", "draws nothing"),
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
    let many: String = (0..20_001).map(|i| format!("L {i} {} ", i % 7)).collect();
    let found = problems(&slide(&format!(
        r#"{{"type": "curve", "path": "M 0 0 {many}"}}"#
    )));
    assert!(found[0].message.contains("at most 5000 steps"), "{found:?}");
    let many: Vec<String> = (0..5001)
        .map(|i| format!(r#"{{"line": [{i}, 1]}}"#))
        .collect();
    let found = problems(&slide(&format!(
        r#"{{"type": "curve", "path": [{}]}}"#,
        many.join(",")
    )));
    assert!(found[0].message.contains("at most 5000 steps"), "{found:?}");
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
    // An arrow to the right has points at its tip and tail only; a star
    // only at its top. A line from below goes to the next best side.
    let (slides, warnings) = make(&slide(
        r##"{"type": "shape", "shape": "arrow_right", "name": "Arrow", "x": 300, "y": 150, "width": 200, "height": 80},
            {"type": "shape", "name": "Below", "x": 420, "y": 400, "width": 100, "height": 50},
            {"type": "line", "name": "Up", "from": "Below", "to": "Arrow"},
            {"type": "shape", "shape": "star", "name": "Star", "x": 700, "y": 150, "width": 100, "height": 100},
            {"type": "line", "name": "Forced", "from": "Below", "to": {"shape": "Star", "side": "left"}},
            {"type": "table", "name": "Grid", "header": [["a", "b"]], "rows": [["1", "2"]], "x": 60, "y": 400, "width": 200},
            {"type": "line", "name": "ToGrid", "from": "Below", "to": "Grid"}"##,
    ));
    let xml = &slides[0];
    let up = shape(xml, "Up");
    // The tip of the arrow, on its right.
    assert_eq!(after(up, "<a:endCxn ", "idx"), "3");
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
