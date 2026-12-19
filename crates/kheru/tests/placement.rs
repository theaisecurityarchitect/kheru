//! Where elements end up: by the layout, on the grid, or exactly.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, render};

/// One point in the units of the file.
const PT: i64 = 12_700;

fn slide(slide: &str) -> (String, Vec<kheru::Problem>) {
    let json = format!(r#"{{"kheru": 1, "slides": [{slide}]}}"#);
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    (
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml"),
        out.warnings,
    )
}

/// Left, top, width and height of the shape with this name, in points.
fn frame(xml: &str, name: &str) -> [f64; 4] {
    let at = xml
        .find(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no shape named {name} in {xml}"));
    let rest = &xml[at..];
    let number = |key: &str| -> f64 {
        let from = rest.find(key).unwrap() + key.len();
        let value: i64 = rest[from..from + rest[from..].find('"').unwrap()]
            .parse()
            .unwrap();
        value as f64 / PT as f64
    };
    [
        number("<a:off x=\""),
        number(" y=\""),
        number("<a:ext cx=\""),
        number(" cy=\""),
    ]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn exact_places_are_kept_in_every_unit() {
    let (xml, warnings) = slide(
        r#"{"layout": "blank", "title": "Places", "elements": [
            {"type": "shape", "shape": "rect", "name": "Points", "x": 100, "y": 50, "width": 200, "height": 100},
            {"type": "shape", "shape": "rect", "name": "Units", "x": "2.54cm", "y": "1in", "width": "25.4mm", "height": "96px"},
            {"type": "shape", "shape": "rect", "name": "Shares", "x": "50%", "y": "50%", "width": "25%", "height": "10%"},
            {"type": "shape", "shape": "rect", "name": "Turned", "x": 500, "y": 50, "width": 100, "height": 40, "rotate": 90}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    assert_eq!(frame(&xml, "Points"), [100.0, 50.0, 200.0, 100.0]);
    assert_eq!(frame(&xml, "Units"), [72.0, 72.0, 72.0, 72.0]);
    // The slide is 960 by 540 points.
    assert_eq!(frame(&xml, "Shares"), [480.0, 270.0, 240.0, 54.0]);
    assert!(xml.contains(r#"<a:xfrm rot="5400000">"#), "{xml}");
}

#[test]
fn the_grid_has_twelve_columns_and_six_rows() {
    let (xml, warnings) = slide(
        r#"{"title": "Grid", "layout": "title_only", "elements": [
            {"type": "shape", "shape": "rect", "name": "All", "area": [1, 1, 12, 6], "fill": "subtle"},
            {"type": "shape", "shape": "rect", "name": "Left", "area": [1, 1, 6, 6], "fill": "none", "stroke": "text"},
            {"type": "shape", "shape": "rect", "name": "Right", "area": [7, 1, 6, 6], "fill": "none", "stroke": "text"},
            {"type": "shape", "shape": "rect", "name": "Cell", "area": [12, 6, 1, 1], "fill": "none", "stroke": "text"}
        ]}"#,
    );
    // The shapes lie on top of each other on purpose.
    assert!(
        warnings.iter().all(|w| w.message.contains("on top of")),
        "{warnings:?}"
    );
    let [all, left, right, cell] = ["All", "Left", "Right", "Cell"].map(|name| frame(&xml, name));
    // The halves are as wide as each other, start and end with the whole,
    // and leave a gap between them.
    assert!(near(left[2], right[2]));
    assert!(near(left[0], all[0]) && near(right[0] + right[2], all[0] + all[2]));
    assert!(right[0] > left[0] + left[2]);
    assert!(near(left[1], all[1]) && near(left[3], all[3]));
    // The last cell ends where the whole ends.
    assert!(near(cell[0] + cell[2], all[0] + all[2]) && near(cell[1] + cell[3], all[1] + all[3]));
    assert!(near(
        cell[2] * 12.0 + (right[0] - left[0] - left[2]) * 11.0,
        all[2]
    ));
    // The whole grid is on the slide, below the title.
    assert!(all[0] > 0.0 && all[0] + all[2] < 960.0 && all[1] > 60.0 && all[1] + all[3] < 540.0);
}

#[test]
fn elements_in_the_body_follow_each_other_unless_placed() {
    let (xml, warnings) = slide(
        r#"{"title": "Flow", "content": [
            {"type": "shape", "shape": "rect", "name": "First", "height": 60},
            {"type": "shape", "shape": "rect", "name": "Second", "height": 60},
            {"type": "shape", "shape": "rect", "name": "Placed", "x": 700, "y": 400, "width": 100, "height": 50}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    let [first, second] = ["First", "Second"].map(|name| frame(&xml, name));
    assert!(near(first[0], second[0]) && near(first[2], second[2]));
    assert!(second[1] >= first[1] + first[3], "{first:?} {second:?}");
    assert_eq!(frame(&xml, "Placed"), [700.0, 400.0, 100.0, 50.0]);
}

#[test]
fn doubtful_places_are_pointed_out() {
    let found = |element: &str| {
        let (_, warnings) = slide(&format!(
            r#"{{"layout": "blank", "title": "Places", "elements": [{element}]}}"#
        ));
        warnings
            .into_iter()
            .map(|w| w.message)
            .collect::<Vec<_>>()
            .join("; ")
    };
    assert!(found(r#"{"type": "shape", "shape": "rect"}"#).contains("no position"));
    assert!(
        found(
            r#"{"type": "shape", "shape": "rect", "x": 900, "y": 10, "width": 200, "height": 50}"#
        )
        .contains("beyond the slide")
    );
    assert!(
        found(
            r#"{"type": "shape", "shape": "rect", "x": 2000, "y": 10, "width": 20, "height": 50}"#
        )
        .contains("outside the slide")
    );

    let json = r#"{"kheru": 1, "slides": [{"layout": "blank", "title": "Places", "elements": [
        {"type": "shape", "shape": "rect", "area": [10, 1, 4, 1]}]}]}"#;
    let err = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap_err();
    assert_eq!(err.problems[0].path, "/slides/0/elements/0/area");
}

#[test]
fn a_name_given_by_the_author_is_written_as_it_is() {
    let (xml, _) = slide(
        r#"{"title": "Names", "content": [
            {"type": "shape", "shape": "rect", "name": "Budget box", "height": 60},
            {"type": "shape", "shape": "rect", "height": 60}
        ]}"#,
    );
    assert!(xml.contains(r#"name="Budget box""#), "{xml}");
    // Shapes without a name of their own get one that tells them apart.
    assert_eq!(xml.matches(r#"name="Shape "#).count(), 1, "{xml}");
}

#[test]
fn a_text_box_alone_starts_at_the_top_and_is_as_tall_as_its_text() {
    let long = "Text that is long enough to fill several lines in a narrow column. ".repeat(6);
    let (xml, warnings) = slide(&format!(
        r#"{{"title": "T", "content": {{"type": "text", "name": "Columns", "columns": 3,
            "content": ["{long}", "{long}"]}}}}"#
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let [_, top, _, height] = frame(&xml, "Columns");
    // Below the title, in the upper half of a slide 540 points high.
    assert!(top > 80.0 && top < 200.0, "top {top}");
    assert!(height > 100.0, "height {height}");
    assert!(xml.contains("numCol=\"3\""), "{xml}");
    // The text keeps its size, and the second paragraph stands apart.
    assert!(!xml.contains("fontScale"), "{xml}");
    assert!(xml.contains("<a:spcBef>"), "{xml}");
}

/// What says how large it is gets that size, in a column as well.
#[test]
fn a_size_without_a_place_is_kept() {
    let (xml, warnings) = slide(
        r#"{"title": "Sized", "content": [
            {"type": "text", "name": "Read", "content": "Short", "width": 300, "height": 50},
            {"type": "chart", "name": "Seen", "kind": "bar", "alt": "Bars", "width": "50%", "height": 180,
             "categories": ["A", "B"], "series": [{"name": "One", "values": [1, 2]}]},
            {"type": "shape", "shape": "rect", "name": "Wide", "height": 40}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    let [read, seen, wide] = ["Read", "Seen", "Wide"].map(|name| frame(&xml, name));
    assert!(near(read[2], 300.0) && near(read[3], 50.0), "{read:?}");
    assert!(near(seen[2], 480.0) && near(seen[3], 180.0), "{seen:?}");
    // What is read stands at the left, what is looked at in the middle.
    assert!(near(read[0], wide[0]), "{read:?} {wide:?}");
    assert!(near(seen[0] + 240.0, wide[0] + wide[2] / 2.0), "{seen:?}");
    assert!(read[1] + read[3] <= seen[1] && seen[1] + seen[3] <= wide[1]);
}

#[test]
fn a_size_there_is_no_room_for_is_told() {
    let (xml, warnings) = slide(
        r#"{"title": "Sized", "content": [
            {"type": "shape", "shape": "rect", "name": "Big", "width": 3000, "height": 60}
        ]}"#,
    );
    let big = frame(&xml, "Big");
    assert!(big[0] > 0.0 && big[0] + big[2] < 960.0, "{big:?}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].path, "/slides/0/content/0/width");
    assert!(warnings[0].message.contains("there is room for"));
}

/// What has no effect is told, with the place of the property.
#[test]
fn what_does_nothing_is_told() {
    let chart = |more: &str| {
        format!(r#"{{"type": "chart", "alt": "A chart", "categories": ["A", "B"], {more}}}"#)
    };
    let shape = |more: &str| format!(r#"{{"type": "shape", {more}}}"#);
    let values = r#""series": [{"name": "S", "values": [1, 2]}]"#;
    for (element, path, word) in [
        (
            shape(r#""shape": "ellipse", "content": "A", "radius": 5"#),
            "/radius",
            "radius",
        ),
        (shape(r#""shape": "rect", "color": "bad""#), "", "color"),
        (
            shape(r#""shape": "rect", "area": [1, 1, 6, 6], "width": 5"#),
            "/width",
            "area",
        ),
        (
            chart(&format!(r#""kind": "line", "gap": 50, {values}"#)),
            "/gap",
            "gap",
        ),
        (
            chart(&format!(r#""kind": "pie", "hole": 50, {values}"#)),
            "/hole",
            "hole",
        ),
        (
            chart(&format!(r#""kind": "column", "filled": true, {values}"#)),
            "/filled",
            "filled",
        ),
        (
            chart(r#""kind": "column", "series": [{"name": "S", "values": [1, 2], "x": [1, 2]}]"#),
            "/series/0/x",
            "x",
        ),
        (
            r#"{"type": "code", "text": "let a = 1;", "language": "rust", "first_line": 7}"#
                .to_owned(),
            "/first_line",
            "line_numbers",
        ),
        (
            r#"{"type": "code", "text": "let a = 1;", "language": "rust", "marked_fill": "good"}"#
                .to_owned(),
            "/marked_fill",
            "marked_lines",
        ),
        (
            r#"{"type": "numbers", "items": [{"value": "5", "label": "plants", "state": "good"}]}"#
                .to_owned(),
            "/items/0/state",
            "detail",
        ),
        (
            r#"{"type": "text", "content": [{"type": "strong", "text": "A", "align": "right"}]}"#
                .to_owned(),
            "",
            "align",
        ),
    ] {
        let (_, warnings) = slide(&format!(r#"{{"title": "Idle", "content": [{element}]}}"#));
        assert!(
            warnings.iter().any(|w| {
                w.path.starts_with("/slides/0/content/0")
                    && w.path.ends_with(path)
                    && w.message.contains(&format!("\"{word}\""))
            }),
            "{element}: {warnings:?}"
        );
    }
}

#[test]
fn a_height_a_table_is_given_is_taken() {
    let (xml, warnings) = slide(
        r#"{"title": "Sized", "content": [
            {"type": "table", "name": "T", "height": 250, "header": [["A", "B"]], "rows": [["1", "2"], ["3", "4"]]},
            {"type": "shape", "shape": "rect", "name": "After", "height": 40}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    let [table, after] = ["T", "After"].map(|name| frame(&xml, name));
    assert!(near(table[3], 250.0), "{table:?}");
    assert!(after[1] >= table[1] + 250.0 && after[1] < table[1] + 290.0);
}

#[test]
fn a_turned_element_gets_the_room_it_takes() {
    let (xml, warnings) = slide(
        r#"{"title": "Turned", "content": [
            {"type": "shape", "shape": "rect", "name": "Turned", "width": 200, "height": 60, "rotate": 90},
            {"type": "shape", "shape": "rect", "name": "After", "width": 300, "height": 60}
        ]}"#,
    );
    assert_eq!(warnings, Vec::new());
    let [turned, after] = ["Turned", "After"].map(|name| frame(&xml, name));
    assert_eq!((turned[2], turned[3]), (200.0, 60.0));
    // Its lower end is half its width below its middle.
    assert!(turned[1] + 30.0 + 100.0 <= after[1], "{turned:?} {after:?}");
    let (_, warnings) = slide(
        r#"{"title": "On top", "layout": "title_only", "elements": [
            {"type": "shape", "shape": "rect", "name": "One", "content": "One", "x": 300, "y": 200, "width": 200, "height": 60, "rotate": 90},
            {"type": "shape", "shape": "rect", "name": "Two", "content": "Two", "x": 350, "y": 290, "width": 100, "height": 60}
        ]}"#,
    );
    assert!(
        warnings[0].message.contains("lies on top of"),
        "{warnings:?}"
    );
}

#[test]
fn a_formula_of_a_chosen_width_stands_where_it_is_aligned() {
    for (align, left) in [("left", 0.0), ("center", 1.0), ("right", 2.0)] {
        let (xml, _) = slide(&format!(
            r#"{{"title": "Sized", "content": [
                {{"type": "equation", "name": "E", "tex": "a", "align": "{align}", "width": 300, "height": 60}},
                {{"type": "shape", "shape": "rect", "name": "All", "height": 60}}
            ]}}"#
        ));
        let [e, all] = ["E", "All"].map(|name| frame(&xml, name));
        assert!(
            near(e[0], all[0] + (all[2] - 300.0) / 2.0 * left),
            "{align} {e:?}"
        );
    }
}

/// The same hint for many places must not crowd out another one.
#[test]
fn many_equal_hints_do_not_hide_the_others() {
    let piece = r#"{"type": "strong", "text": "A ", "align": "left", "leading": 2}"#;
    let shape = r#"{"type": "shape", "shape": "ellipse", "radius": 3, "height": 5}"#;
    let (_, warnings) = slide(&format!(
        r#"{{"title": "Many", "content": [[{}], {}, {{"type": "shape", "shape": "rect", "width": 3000, "height": 9}}]}}"#,
        [piece; 200].join(","),
        [shape; 30].join(",")
    ));
    let of = |word: &str| warnings.iter().filter(|w| w.message.contains(word)).count();
    assert_eq!((of("\"align\""), of("\"leading\"")), (1, 1), "{warnings:?}");
    assert_eq!(of("\"radius\""), 10);
    assert!(
        warnings
            .iter()
            .any(|w| w.path.ends_with("/width") && w.message.contains("there is room for")),
        "{warnings:?}"
    );
}
