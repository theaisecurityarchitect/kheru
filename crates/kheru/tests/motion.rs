//! Movement: how slides appear, and how elements come, stand out, move
//! and leave.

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

/// A box with an effect.
fn boxed(name: &str, animate: &str) -> String {
    // Each box has a place of its own, by the first letter of its name.
    let x = 60 + 120 * (name.as_bytes()[0] - b'A') as u32 % 840;
    format!(
        r#"{{"type": "shape", "name": "{name}", "content": "x", "x": {x}, "y": 200, "width": 100, "height": 60, "animate": {animate}}}"#
    )
}

/// The number a named shape has in the file.
fn id_of(xml: &str, name: &str) -> String {
    let at = xml
        .find(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no {name}"));
    let head = &xml[xml[..at].rfind("<p:cNvPr").unwrap()..at];
    let rest = &head[head.find("id=\"").unwrap() + 4..];
    rest[..rest.find('"').unwrap()].to_owned()
}

/// The timeline of a slide.
fn timing(xml: &str) -> &str {
    let start = xml.find("<p:timing>").expect("a timeline");
    &xml[start..xml.find("</p:timing>").unwrap()]
}

/// All values of an attribute, in order.
fn all<'a>(xml: &'a str, attr: &str) -> Vec<&'a str> {
    let key = format!(" {attr}=\"");
    xml.match_indices(&key)
        .map(|(i, _)| {
            let rest = &xml[i + key.len()..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect()
}

#[test]
fn a_transition_is_a_word_or_an_object() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "slides": [
        {"title": "A", "transition": "fade"},
        {"title": "B", "transition": {"kind": "push", "from": "bottom"}},
        {"title": "C", "transition": {"kind": "wipe"}},
        {"title": "D", "transition": {"kind": "split", "orientation": "vertical", "direction": "in"}},
        {"title": "E", "transition": {"kind": "fade", "through_black": true, "duration": 1.5, "after": 3, "click": false}},
        {"title": "F", "transition": {"kind": "morph", "by": "word"}},
        {"title": "G", "transition": {"kind": "gallery", "from": "left"}},
        {"title": "H", "transition": "none"},
        {"title": "I"}
    ]}"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(slides[0].contains(r#"<p:transition spd="med"><p:fade/></p:transition>"#));
    // What comes from the bottom moves up.
    assert!(slides[1].contains(r#"<p:push dir="u"/>"#));
    assert!(slides[2].contains(r#"<p:wipe dir="r"/>"#));
    assert!(slides[3].contains(r#"<p:split orient="vert" dir="in"/>"#));
    // A length needs the newer notation; the older one stands beside it.
    assert!(slides[4].contains(
        r#"<p:transition spd="slow" p14:dur="1500" advClick="0" advTm="3000"><p:fade thruBlk="1"/></p:transition></mc:Choice><mc:Fallback><p:transition spd="slow" advClick="0" advTm="3000"><p:fade thruBlk="1"/></p:transition></mc:Fallback>"#
    ));
    // A program that knows no morph fades.
    assert!(slides[5].contains(r#"Requires="p159""#));
    assert!(slides[5].contains(r#"<p159:morph option="byWord"/>"#));
    assert!(slides[5].contains(
        r#"<mc:Fallback><p:transition spd="med"><p:fade/></p:transition></mc:Fallback>"#
    ));
    assert!(slides[6].contains(r#"<p14:gallery dir="r"/>"#));
    assert!(!slides[7].contains("p:transition"));
    assert!(!slides[8].contains("p:transition"));
    // The transition stands after the colour map and before the timeline.
    assert!(slides[0].find("</p:clrMapOvr>").unwrap() < slides[0].find("<p:transition").unwrap());
}

#[test]
fn the_presentation_says_how_slides_appear_unless_they_say_it() {
    let (slides, _) = make(
        r#"{"kheru": 1, "transition": {"kind": "fade", "duration": 0.4}, "slides": [
        {"title": "A"}, {"title": "B", "transition": "push"}, {"title": "C", "transition": "none"}
    ]}"#,
    );
    assert!(slides[0].contains(r#"p14:dur="400""#) && slides[0].contains("<p:fade/>"));
    assert!(slides[1].contains(r#"<p:push dir="l"/>"#) && !slides[1].contains("p:fade"));
    assert!(!slides[2].contains("p:transition"));
}

#[test]
fn transitions_are_checked() {
    let p = problems(r#"{"kheru": 1, "slides": [{"title": "A", "transition": "fad"}]}"#);
    assert!(
        p[0].path == "/slides/0/transition" && p[0].to_string().contains("fade"),
        "{p:?}"
    );
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "A", "transition": {"kind": "flip", "from": "top"}}]}"#,
    );
    assert!(p[0].message.contains("left or the right"), "{p:?}");
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "A", "transition": {"kind": "fade", "duration": 0}}]}"#,
    );
    assert_eq!(p[0].path, "/slides/0/transition/duration");
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "A", "transition": {"kind": "fade", "after": 1e9}}]}"#,
    );
    assert_eq!(p[0].path, "/slides/0/transition/after");
    let (_, warnings) = make(
        r#"{"kheru": 1, "slides": [{"title": "A", "transition": {"kind": "fade", "from": "left", "click": false}}]}"#,
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.path == "/slides/0/transition/from")
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.path == "/slides/0/transition/click")
    );
}

#[test]
fn an_effect_is_written_the_way_powerpoint_writes_it() {
    let (slides, warnings) = make(&slide(&boxed("A", r#""fade""#)));
    assert!(warnings.is_empty(), "{warnings:?}");
    let id = id_of(&slides[0], "A");
    let t = timing(&slides[0]);
    let tgt = format!(r#"<p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl>"#);
    let expected = format!(
        concat!(
            r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>"#,
            r#"<p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>"#,
            r#"<p:par><p:cTn id="3" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst>"#,
            r#"<p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>"#,
            r#"<p:par><p:cTn id="5" presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect">"#,
            r#"<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>"#,
            r#"<p:set><p:cBhvr><p:cTn id="6" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>{tgt}"#,
            r#"<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>"#,
            r#"<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="7" dur="500"/>{tgt}</p:cBhvr></p:animEffect>"#,
            r#"</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn>"#,
            r#"<p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst>"#,
            r#"<p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst>"#,
            r#"</p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>"#,
            r#"<p:bldLst><p:bldP spid="{id}" grpId="0" animBg="1"/></p:bldLst>"#
        ),
        tgt = tgt,
        id = id
    );
    assert_eq!(t, expected);
    // The timeline is the last thing of the slide.
    assert!(slides[0].ends_with("</p:timing></p:sld>"));
}

#[test]
fn every_effect_has_its_preset() {
    let cases = [
        (r#""appear""#, "1", "entr", "0"),
        (r#""fly_in""#, "2", "entr", "4"),
        (r#"{"effect": "fly_in", "from": "left"}"#, "2", "entr", "8"),
        (r#""float_in""#, "42", "entr", "0"),
        (
            r#"{"effect": "float_in", "from": "top"}"#,
            "47",
            "entr",
            "0",
        ),
        (r#""wipe""#, "22", "entr", "8"),
        (r#"{"effect": "wipe", "from": "top"}"#, "22", "entr", "1"),
        (r#""split""#, "16", "entr", "37"),
        (
            r#"{"effect": "split", "direction": "in", "orientation": "horizontal"}"#,
            "16",
            "entr",
            "26",
        ),
        (r#""zoom""#, "53", "entr", "16"),
        (r#""dissolve""#, "9", "entr", "0"),
        (r#""wheel""#, "21", "entr", "1"),
        (r#""grow""#, "6", "emph", "0"),
        (r#""spin""#, "8", "emph", "0"),
        (r#""pulse""#, "26", "emph", "0"),
        (r#""teeter""#, "32", "emph", "0"),
        (r#""transparency""#, "9", "emph", "0"),
        (
            r#"{"effect": "move", "path": "M 0 0 L 96 0"}"#,
            "0",
            "path",
            "0",
        ),
        (r#""disappear""#, "1", "exit", "0"),
        (r#""fade_out""#, "10", "exit", "0"),
        (r#"{"effect": "fly_out", "to": "right"}"#, "2", "exit", "2"),
        (r#""float_out""#, "42", "exit", "0"),
        (r#""wipe_out""#, "22", "exit", "8"),
        (r#""split_out""#, "16", "exit", "37"),
        (r#""zoom_out""#, "53", "exit", "32"),
        (r#""dissolve_out""#, "9", "exit", "0"),
        (r#""blinds""#, "3", "entr", "10"),
        (
            r#"{"effect": "blinds", "orientation": "vertical"}"#,
            "3",
            "entr",
            "5",
        ),
        (r#""checkerboard""#, "5", "entr", "10"),
        (r#""random_bars""#, "14", "entr", "10"),
        (r#""box""#, "4", "entr", "16"),
        (
            r#"{"effect": "box_out", "direction": "out"}"#,
            "4",
            "exit",
            "32",
        ),
        (r#""circle""#, "6", "entr", "16"),
        (r#""diamond""#, "8", "entr", "16"),
        (r#""plus""#, "13", "entr", "16"),
        (r#""wedge_out""#, "20", "exit", "0"),
        (r#""strips""#, "18", "entr", "12"),
        (r#"{"effect": "strips", "from": "left"}"#, "18", "entr", "6"),
        (r#""peek""#, "12", "entr", "4"),
        (r#"{"effect": "peek_out", "to": "top"}"#, "12", "exit", "1"),
        (r#""stretch""#, "17", "entr", "10"),
        (r#""swivel_out""#, "45", "exit", "0"),
        (r#""grow_turn""#, "31", "entr", "0"),
        (r#""rise""#, "37", "entr", "0"),
        (r#""rise_out""#, "37", "exit", "0"),
        (r#""bounce""#, "26", "entr", "0"),
        (r#""bounce_out""#, "26", "exit", "0"),
        (r#""spinner""#, "49", "entr", "0"),
        (r#""expand""#, "55", "entr", "0"),
        (r#""compress_out""#, "50", "exit", "0"),
        (r#""fill_color""#, "1", "emph", "2"),
        (r#""text_color""#, "3", "emph", "2"),
        (r#""color_pulse""#, "27", "emph", "0"),
        (r#""darken""#, "24", "emph", "0"),
        (r#""lighten""#, "30", "emph", "0"),
        (r#""desaturate""#, "25", "emph", "0"),
        (r#""complementary""#, "23", "emph", "0"),
        (r#""bold""#, "15", "emph", "0"),
        (r#""underline""#, "18", "emph", "0"),
        (r#""wave""#, "34", "emph", "0"),
    ];
    for (animate, preset, class, subtype) in cases {
        let (slides, warnings) = make(&slide(&boxed("A", animate)));
        assert!(warnings.is_empty(), "{animate}: {warnings:?}");
        let t = timing(&slides[0]);
        assert_eq!(all(t, "presetID"), [preset], "{animate}");
        assert_eq!(all(t, "presetClass"), [class], "{animate}");
        assert_eq!(all(t, "presetSubtype"), [subtype], "{animate}");
        // The numbers of the nodes count up without a gap.
        let ids: Vec<u32> = all(t, "id").iter().map(|i| i.parse().unwrap()).collect();
        assert_eq!(ids, (1..=ids.len() as u32).collect::<Vec<_>>(), "{animate}");
    }
}

#[test]
fn amounts_paths_and_times_reach_the_file() {
    let (slides, _) = make(&slide(
        &[
            boxed("A", r#"{"effect": "grow", "amount": 2}"#),
            boxed(
                "B",
                r#"{"effect": "spin", "amount": -90, "repeat": 3, "reverse": true}"#,
            ),
            boxed("C", r#"{"effect": "transparency", "amount": 0.25}"#),
            boxed(
                "D",
                r#"{"effect": "move", "path": "M 0 0 C 0 -54 96 -54 96 0 Z", "duration": 3}"#,
            ),
            boxed(
                "E",
                r#"{"effect": "fade_out", "duration": 2, "delay": 1.5}"#,
            ),
        ]
        .join(","),
    ));
    let t = timing(&slides[0]);
    assert!(t.contains(r#"<p:by x="200000" y="200000"/>"#));
    assert!(t.contains(r#"<p:animRot by="-5400000">"#));
    assert!(t.contains(r#"repeatCount="3000" autoRev="1""#));
    assert!(t.contains(r#"<p:strVal val="0.75"/>"#) && t.contains(r#"prLst="opacity: 0.75""#));
    // A path is counted in shares of the slide: 96 of 960 points, 54 of 540.
    assert!(
        t.contains(r#"path="M 0 0 C 0 -0.1 0.1 -0.1 0.1 0 Z E""#),
        "{t}"
    );
    assert!(t.contains(r#"dur="3000" fill="hold""#));
    // What leaves is hidden at the end of its effect, and waits first.
    assert!(t.contains(r#"<p:cond delay="1500"/>"#));
    assert!(t.contains(r#"dur="2000"/>"#));
    assert!(t.contains(r#"<p:cond delay="1999"/>"#));
}

#[test]
fn effects_start_with_a_click_together_or_one_after_the_other() {
    let (slides, _) = make(&slide(
        &[
            boxed("A", r#""fade""#),
            boxed("B", r#"{"effect": "fade", "start": "with"}"#),
            boxed(
                "C",
                r#"{"effect": "fade", "start": "after", "duration": 2}"#,
            ),
            boxed("D", r#"{"effect": "fade", "start": "after"}"#),
            boxed("E", r#""fade""#),
        ]
        .join(","),
    ));
    let t = timing(&slides[0]);
    assert_eq!(
        all(t, "nodeType"),
        [
            "tmRoot",
            "mainSeq",
            "clickEffect",
            "withEffect",
            "afterEffect",
            "afterEffect",
            "clickEffect"
        ]
    );
    // Two clicks; in the first, three moments: at once, when the first two
    // are over, and when the third is over too.
    assert_eq!(t.matches(r#"<p:cond delay="indefinite"/>"#).count(), 2);
    assert!(
        t.contains(r#"<p:cTn id="11" fill="hold"><p:stCondLst><p:cond delay="500"/>"#),
        "{t}"
    );
    assert!(
        t.contains(r#"fill="hold"><p:stCondLst><p:cond delay="2500"/>"#),
        "{t}"
    );

    // A slide whose first effect needs no click starts by itself.
    let (slides, _) = make(&slide(&boxed(
        "A",
        r#"{"effect": "fade", "start": "after"}"#,
    )));
    let t = timing(&slides[0]);
    assert!(t.contains(
        r#"<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>"#
    ));
    assert_eq!(all(t, "nodeType")[2], "afterEffect");
}

#[test]
fn order_decides_what_plays_first_and_several_effects_follow_each_other() {
    let (slides, warnings) = make(&slide(
        &[
            boxed("A", r#"["fade", {"effect": "fade_out", "start": "after"}]"#),
            boxed("B", r#"{"effect": "wipe", "order": -1}"#),
        ]
        .join(","),
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    let (a, b) = (id_of(&slides[0], "A"), id_of(&slides[0], "B"));
    assert_eq!(all(t, "presetID"), ["22", "10", "10"]);
    assert_eq!(all(t, "presetClass"), ["entr", "entr", "exit"]);
    let first = t.find(&format!(r#"spid="{b}""#)).unwrap();
    assert!(first < t.find(&format!(r#"spid="{a}""#)).unwrap());
    // Each effect of a shape has an entry of its own in the build list.
    assert!(t.contains(&format!(
        r#"<p:bldLst><p:bldP spid="{a}" grpId="0" animBg="1"/><p:bldP spid="{a}" grpId="1" animBg="1"/><p:bldP spid="{b}" grpId="0" animBg="1"/></p:bldLst>"#
    )), "{t}");
}

#[test]
fn text_comes_paragraph_by_paragraph() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "text", "name": "Body", "x": 100, "y": 200, "width": 400, "height": 200,
            "content": [{"type": "list", "items": ["One", ["Two", {"type": "list", "items": ["Two a"]}], "Three"]}],
            "animate": {"effect": "fade", "by": "paragraph"}}"#,
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    let id = id_of(&slides[0], "Body");
    // Four paragraphs; the one below "Two" comes with it.
    assert_eq!(
        all(t, "nodeType")[2..],
        ["clickEffect", "clickEffect", "withEffect", "clickEffect"]
    );
    assert_eq!(all(t, "st"), ["0", "0", "1", "1", "2", "2", "3", "3"]);
    assert!(t.contains(&format!(
        r#"<p:spTgt spid="{id}"><p:txEl><p:pRg st="2" end="2"/></p:txEl></p:spTgt>"#
    )));
    assert!(t.contains(&format!(r#"<p:bldP spid="{id}" grpId="0" build="p"/>"#)));
    // One paragraph in the file for each in the timeline.
    let body = &slides[0][slides[0].find("name=\"Body\"").unwrap()..];
    assert_eq!(
        body[..body.find("</p:sp>").unwrap()]
            .matches("<a:p>")
            .count(),
        4
    );
}

#[test]
fn a_slide_is_built_up_step_by_step() {
    let (slides, warnings) = make(
        r#"{"kheru": 1, "slides": [
        {"title": "Plan", "bullets": ["One", "Two", "Three"], "takeaway": "Sum", "build": "fade"},
        {"title": "Figures", "build": "zoom",
         "numbers": [{"value": "1", "label": "a"}, {"value": "2", "label": "b"}]},
        {"title": "Steps", "build": {"effect": "wipe", "start": "after"},
         "timeline": [{"when": "Q1", "title": "Start"}, {"when": "Q2", "title": "End"}]}
    ]}"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    // Three bullets and the takeaway: four clicks. The title stays.
    let t = timing(&slides[0]);
    assert_eq!(t.matches("clickEffect").count(), 4, "{t}");
    assert!(!t.contains(r#"spid="2""#), "the title is the first shape");
    // A figure comes as a whole, value and label together.
    let t = timing(&slides[1]);
    assert_eq!(t.matches("clickEffect").count(), 2);
    assert!(!t.contains("p:txEl"));
    // The line of a timeline with the first step, then the second, without
    // a click.
    let t = timing(&slides[2]);
    assert_eq!(t.matches("clickEffect").count(), 0);
    assert_eq!(t.matches("afterEffect").count(), 2);
    assert_eq!(t.matches("withEffect").count(), 5);
}

#[test]
fn composed_elements_come_as_a_whole_or_item_by_item() {
    let cards = |animate: &str| {
        slide(&format!(
            r#"{{"type": "cards", "x": 80, "y": 150, "width": 800, "height": 200,
                "items": [{{"title": "One", "text": "a"}}, {{"title": "Two", "text": "b"}}, {{"title": "Three", "text": "c"}}],
                "animate": {animate}}}"#
        ))
    };
    let (slides, _) = make(&cards(r#""fade""#));
    let t = timing(&slides[0]);
    assert_eq!(t.matches("clickEffect").count(), 1);
    assert_eq!(t.matches("withEffect").count(), 5);
    let (slides, _) = make(&cards(r#"{"effect": "fade", "by": "item"}"#));
    assert_eq!(timing(&slides[0]).matches("clickEffect").count(), 3);
}

#[test]
fn groups_lines_tables_charts_and_pictures_move_too() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "group", "name": "G", "animate": "fade", "elements": [
              {"type": "shape", "x": 80, "y": 160, "width": 100, "height": 100},
              {"type": "shape", "x": 200, "y": 160, "width": 100, "height": 100}]},
           {"type": "line", "name": "L", "from": [80, 300], "to": [300, 300], "animate": "wipe"},
           {"type": "table", "name": "Tb", "x": 360, "y": 160, "width": 280, "header": [["A", "B"]], "rows": [["1", "2"]], "animate": "fade"},
           {"type": "chart", "name": "C", "kind": "column", "x": 660, "y": 160, "width": 260, "height": 200,
            "categories": ["a", "b"], "series": [{"name": "s", "values": [1, 2]}], "alt": "Two columns", "animate": "fade"}"#,
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    // The group is one target; what is inside it is not named.
    let targets: Vec<&str> = all(t, "spid");
    for name in ["G", "L", "Tb", "C"] {
        assert!(
            targets.contains(&id_of(&slides[0], name).as_str()),
            "{name}"
        );
    }
    assert_eq!(all(t, "presetID").len(), 4);
    // Of these only the chart is in the build list.
    let c = id_of(&slides[0], "C");
    assert!(t.contains(&format!(
        r#"<p:bldLst><p:bldGraphic spid="{c}" grpId="0"><p:bldAsOne/></p:bldGraphic></p:bldLst>"#
    )));
    assert_eq!(all(t, "grpId").len(), 2);
}

#[test]
fn effects_are_checked() {
    let first = |animate: &str| {
        let p = problems(&slide(&boxed("A", animate)));
        assert!(!p.is_empty(), "{animate} passes");
        (p[0].path.clone(), p[0].to_string())
    };
    let (path, message) = first(r#""fad""#);
    assert!(
        path.ends_with("/animate") && message.contains("fade"),
        "{message}"
    );
    assert!(
        first(r#"{"effect": "fly_in", "to": "left"}"#)
            .1
            .contains("takes \"from\"")
    );
    assert!(
        first(r#"{"effect": "float_in", "from": "left"}"#)
            .1
            .contains("top")
    );
    assert!(
        first(r#"{"effect": "move"}"#)
            .1
            .contains("needs a \"path\"")
    );
    assert!(
        first(r#"{"effect": "move", "path": "M 0 0"}"#)
            .1
            .contains("goes somewhere")
    );
    assert!(
        first(r#"{"effect": "move", "path": "M 0 0 L 99999 0"}"#)
            .1
            .contains("too far")
    );
    assert!(
        first(r#"{"effect": "grow", "amount": 0}"#)
            .0
            .ends_with("/amount")
    );
    assert!(
        first(r#"{"effect": "spin", "amount": 0}"#)
            .0
            .ends_with("/amount")
    );
    assert!(
        first(r#"{"effect": "transparency", "amount": 2}"#)
            .0
            .ends_with("/amount")
    );
    assert!(
        first(r#"{"effect": "fade", "duration": -1}"#)
            .0
            .ends_with("/duration")
    );
    assert!(
        first(r#"{"effect": "fade", "delay": 1e9}"#)
            .0
            .ends_with("/delay")
    );
    assert!(
        first(r#"{"effect": "fade", "repeat": 0}"#)
            .0
            .ends_with("/repeat")
    );
    assert!(
        first(r#"{"effect": "fade", "duration": 60, "repeat": 100}"#)
            .1
            .contains("at most an hour")
    );
    assert!(
        first(r#"["fade", {"effect": "nothing"}]"#)
            .0
            .ends_with("/animate/1/effect")
    );
    let many = format!("[{}]", vec![r#""fade""#; 21].join(","));
    assert!(first(&many).1.contains("at most 20"));

    // An element inside a group cannot move by itself.
    let p = problems(&slide(
        r#"{"type": "group", "elements": [
            {"type": "shape", "x": 80, "y": 160, "width": 100, "height": 100, "animate": "fade"}]}"#,
    ));
    assert!(p[0].message.contains("inside a group"), "{p:?}");

    // Words that do nothing, and an effect in the wrong place, are told.
    let (_, warnings) = make(&slide(
        &[
            boxed(
                "A",
                r#"{"effect": "fade", "amount": 3, "from": "left", "orientation": "vertical"}"#,
            ),
            boxed("B", r#"{"effect": "appear", "duration": 2}"#),
            boxed("C", r#"["fade", "fade"]"#),
            boxed("D", r#"{"effect": "fade", "by": "paragraph"}"#),
        ]
        .join(","),
    ));
    for end in ["/amount", "/from", "/orientation", "/duration", "/by"] {
        assert!(
            warnings.iter().any(|w| w.path.ends_with(end)),
            "{end}: {warnings:?}"
        );
    }
    assert!(
        warnings.iter().any(|w| w.message.contains("already there")),
        "{warnings:?}"
    );
}

#[test]
fn the_number_of_effects_on_a_slide_is_limited() {
    let boxes: Vec<String> = (0..60)
        .map(|i| {
            boxed(
                &format!("S{i}"),
                &format!("[{}]", vec![r#""pulse""#; 17].join(",")),
            )
        })
        .collect();
    let p = problems(&slide(&boxes.join(",")));
    assert!(
        p.iter().any(|p| p.message.contains("1020 effects")),
        "{p:?}"
    );
}

#[test]
fn the_same_input_gives_the_same_file() {
    let json = include_str!("../../../examples/motion.json");
    let a = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let b = render(json.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    assert_eq!(a.pptx, b.pptx);
}

#[test]
fn a_slide_added_to_a_file_moves_and_the_others_stay_as_they_are() {
    let first = render(
        br#"{"kheru": 1, "slides": [{"title": "Old", "bullets": ["a", "b"], "build": "wipe", "transition": "push"}]}"#,
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap();
    let mut assets = Assets::new();
    assets.insert("old.pptx".into(), first.pptx.clone());
    let out = render(
        br#"{"kheru": 1, "edit": "old.pptx", "transition": "fade", "changes": [
            {"add": {"title": "New", "bullets": ["One", "Two"], "build": "fade"}}]}"#,
        &assets,
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let before = text(&sound(&first.pptx), "/ppt/slides/slide1.xml");
    let pkg = sound(&out.pptx);
    // The slide of the file keeps its transition and its timeline.
    assert_eq!(text(&pkg, "/ppt/slides/slide1.xml"), before);
    let added = text(&pkg, "/ppt/slides/slide2.xml");
    assert!(added.contains(r#"<p:transition spd="med"><p:fade/></p:transition>"#));
    assert_eq!(timing(&added).matches("clickEffect").count(), 2);
}

/// The shapes that play, in the order they play: their names, and what
/// starts them.
fn plays(xml: &str) -> Vec<(String, String)> {
    let t = timing(xml);
    t.split("<p:cTn ")
        .filter(|node| node.contains("presetID="))
        .map(|node| {
            let start = node[node.find("nodeType=\"").unwrap() + 10..]
                .split('"')
                .next()
                .unwrap();
            (start.trim_end_matches("Effect").to_owned(), node)
        })
        .map(|(start, node)| {
            // The target stands in a node further in.
            let from = t.find(node).unwrap();
            let id = all(&t[from..], "spid")[0];
            let at = xml.find(&format!("<p:cNvPr id=\"{id}\" name=\"")).unwrap();
            let name = all(&xml[at..], "name")[0];
            (name.to_owned(), start)
        })
        .collect()
}

fn played(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn a_filled_box_comes_with_its_first_paragraph() {
    let (slides, warnings) = make(&slide(
        r#"{"type": "shape", "name": "S", "content": ["One", "", "Two"], "x": 100, "y": 200, "width": 200, "height": 160,
            "animate": {"effect": "fade", "by": "paragraph"}}"#,
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    let id = id_of(&slides[0], "S");
    assert_eq!(
        all(t, "nodeType")[2..],
        ["clickEffect", "withEffect", "clickEffect"]
    );
    let back = format!(r#"<p:spTgt spid="{id}"><p:bg/></p:spTgt>"#);
    assert!(t.find(&back).unwrap() < t.find("<p:pRg").unwrap());
    // The empty paragraph keeps its number and plays no effect.
    assert_eq!(all(t, "st"), ["0", "0", "2", "2"]);
    assert!(t.contains(&format!(
        r#"<p:bldP spid="{id}" grpId="0" build="p" animBg="1"/>"#
    )));
}

#[test]
fn a_slide_is_built_up_in_the_order_of_its_elements() {
    let (slides, warnings) = make(&slide(&format!(
        r#"{{"type": "line", "name": "L", "from": "A", "to": "B"}}, {}, {}, {},
           {{"type": "line", "name": "D", "from": [60, 400], "to": [300, 400], "alt": "The way back"}}"#,
        r#"{"type": "shape", "name": "A", "content": "x", "x": 60, "y": 200, "width": 100, "height": 60}"#,
        r#"{"type": "shape", "name": "Own", "content": "x", "x": 600, "y": 200, "width": 100, "height": 60, "animate": ["zoom", {"effect": "pulse", "start": "after"}]}"#,
        r#"{"type": "shape", "name": "B", "content": "x", "x": 300, "y": 200, "width": 100, "height": 60}"#,
    ))
    .replace(r#""title": "T","#, r#""title": "T", "build": "fade","#));
    assert!(warnings.is_empty(), "{warnings:?}");
    // The line comes with the later of the two it joins; one that is
    // described comes by itself.
    assert_eq!(
        plays(&slides[0]),
        played(&[
            ("A", "click"),
            ("Own", "click"),
            ("Own", "after"),
            ("B", "click"),
            ("L", "with"),
            ("D", "click")
        ])
    );
    // With nothing left to build but the line, it joins what was played.
    let own = |name: &str, x: i32| {
        format!(
            r#"{{"type": "shape", "name": "{name}", "content": "x", "x": {x}, "y": 200, "width": 100, "height": 60, "animate": "zoom"}}"#
        )
    };
    let (slides, _) = make(
        &slide(&format!(
            r#"{}, {}, {{"type": "line", "name": "L", "from": "A", "to": "B"}}"#,
            own("A", 60),
            own("B", 300)
        ))
        .replace(r#""title": "T","#, r#""title": "T", "build": "fade","#),
    );
    assert_eq!(
        plays(&slides[0]),
        played(&[("A", "click"), ("B", "click"), ("L", "with")])
    );
    // One element, one click, and nothing to complain about.
    for body in [
        r#""bullets": ["One"]"#,
        r#""chart": {"kind": "column", "categories": ["a"], "series": [{"name": "s", "values": [1]}], "alt": "One"}"#,
    ] {
        let (slides, warnings) = make(&format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "build": "fade", {body}}}]}}"#
        ));
        assert!(warnings.is_empty(), "{body}: {warnings:?}");
        assert_eq!(plays(&slides[0]).len(), 1, "{body}");
    }
}

#[test]
fn an_order_that_parts_two_effects_is_pointed_out() {
    let said = |list: &[String]| {
        let (_, warnings) = make(&slide(&list.join(",")));
        warnings.iter().map(|w| w.path.clone()).collect::<Vec<_>>()
    };
    // B was to come with A, which now comes later.
    assert_eq!(
        said(&[
            boxed("C", r#""fade""#),
            boxed("A", r#"{"effect": "fade", "order": 5}"#),
            boxed("B", r#"{"effect": "fade", "start": "with"}"#),
        ]),
        ["/slides/0/elements/2/animate"]
    );
    // B comes first and starts the slide by itself.
    assert_eq!(
        said(&[
            boxed("A", r#""fade""#),
            boxed("B", r#"{"effect": "fade", "start": "with", "order": -5}"#),
        ]),
        ["/slides/0/elements/1/animate"]
    );
    assert!(
        said(&[
            boxed("A", r#"{"effect": "fade", "order": 2}"#),
            boxed("B", r#"{"effect": "fade", "start": "with", "order": 2}"#),
            boxed("C", r#""fade""#),
        ])
        .is_empty()
    );
}

#[test]
fn the_transition_of_the_presentation_is_looked_at_once() {
    let deck = |transition: &str| {
        format!(
            r#"{{"kheru": 1, "transition": {transition}, "slides": [{{"title": "A"}}, {{"title": "B"}}, {{"title": "C"}}]}}"#
        )
    };
    let (_, warnings) = make(&deck(r#"{"kind": "fade", "from": "left"}"#));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(
        problems(&deck(r#"{"kind": "fade", "duration": -1}"#)).len(),
        1
    );
    // Also when every slide says it for itself.
    let found = problems(
        r#"{"kheru": 1, "transition": {"kind": "flip", "from": "top"}, "slides": [{"title": "A", "transition": "cut"}]}"#,
    );
    assert_eq!(found[0].path, "/transition/from");

    let first = render(
        br#"{"kheru": 1, "slides": [{"title": "Old"}]}"#,
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap();
    let mut assets = Assets::new();
    assets.insert("old.pptx".into(), first.pptx);
    let out = render(
        br#"{"kheru": 1, "edit": "old.pptx", "transition": "fade", "changes": [{"slide": 1, "notes": "x"}]}"#,
        &assets,
        &Limits::default(),
    )
    .unwrap();
    assert!(
        out.warnings.iter().any(|w| w.path == "/transition"),
        "{:?}",
        out.warnings
    );
}

#[test]
fn no_transition_still_says_when_the_slide_moves_on() {
    let one = |t: &str| {
        make(&format!(
            r#"{{"kheru": 1, "slides": [{{"title": "A", "transition": {t}}}]}}"#
        ))
    };
    let (slides, warnings) = one(r#"{"kind": "none", "after": 4}"#);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(slides[0].contains(r#"<p:transition spd="med" advTm="4000"/>"#));
    let (_, warnings) = one(
        r#"{"kind": "none", "click": false, "duration": 2, "from": "left", "through_black": true}"#,
    );
    for key in ["click", "duration", "from", "through_black"] {
        assert!(
            warnings
                .iter()
                .any(|w| w.path.ends_with(&format!("/{key}"))),
            "{key}: {warnings:?}"
        );
    }
    let (slides, _) = one(r#"{"kind": "morph", "duration": 1}"#);
    assert!(slides[0].contains(&format!(
        r#"xmlns:p14="{}""#,
        "http://schemas.microsoft.com/office/powerpoint/2010/main"
    )));
    assert!(slides[0].contains(r#"p14:dur="1000""#));
}

#[test]
fn what_rounds_to_nothing_and_what_is_not_used_is_said() {
    let p = problems(&slide(&boxed(
        "A",
        r#"[{"effect": "fade", "duration": -1}]"#,
    )));
    assert_eq!(p[0].path, "/slides/0/elements/0/animate/0/duration");
    for animate in [
        r#"{"effect": "spin", "amount": 1e-9}"#,
        r#"{"effect": "move", "path": "M 0 0 L 1e-9 0"}"#,
    ] {
        assert!(
            !problems(&slide(&boxed("A", animate))).is_empty(),
            "{animate}"
        );
    }
    let (slides, warnings) = make(&slide(&boxed(
        "A",
        r#"{"effect": "transparency", "repeat": 3, "reverse": true}"#,
    )));
    assert!(
        warnings.iter().any(|w| w.path.ends_with("/repeat")),
        "{warnings:?}"
    );
    assert!(!timing(&slides[0]).contains("repeatCount"));
}

#[test]
fn the_limits_of_effects_hold_at_their_edge() {
    let limits = |slide: usize, all: usize| Limits {
        max_effects_per_slide: slide,
        max_effects: all,
        ..Limits::default()
    };
    let one = r#"{"title": "T", "bullets": ["a", "b", "c"], "build": "fade"}"#;
    let deck = format!(r#"{{"kheru": 1, "slides": [{one}, {one}]}}"#);
    let run = |l: &Limits| {
        check(deck.as_bytes(), &Assets::new(), l)
            .map(|_| ())
            .map_err(|f| f.to_string())
    };
    assert!(run(&limits(3, 6)).is_ok());
    assert!(run(&limits(2, 6)).unwrap_err().contains("plays 3 effects"));
    assert!(
        run(&limits(3, 5))
            .unwrap_err()
            .contains("more than 5 effects")
    );
    // A long path counts as several effects.
    let path = format!("M 0 0 {}", "L 123.4 56.7 L 12.3 45.6 ".repeat(200));
    let deck = slide(&boxed(
        "A",
        &format!(r#"{{"effect": "move", "path": "{path}"}}"#),
    ));
    assert!(check(deck.as_bytes(), &Assets::new(), &limits(5, 100)).is_err());
}

/// A chart of two series and three categories.
fn chart(animate: &str) -> String {
    slide(&format!(
        r#"{{"type": "chart", "name": "C", "kind": "column", "x": 60, "y": 160, "width": 400, "height": 260,
            "categories": ["a", "b", "c"], "alt": "Columns", "animate": {animate},
            "series": [{{"name": "s", "values": [1, 2, 3]}}, {{"name": "t", "values": [3, 2, 1]}}]}}"#
    ))
}

#[test]
fn a_chart_comes_step_by_step() {
    for (by, build, steps, first) in [
        ("series", "series", 3, ("0", "-3", "series")),
        ("category", "category", 4, ("-3", "0", "category")),
        ("series_point", "seriesEl", 7, ("0", "0", "ptInSeries")),
        (
            "category_point",
            "categoryEl",
            7,
            ("0", "0", "ptInCategory"),
        ),
    ] {
        let (slides, warnings) = make(&chart(&format!(r#"{{"effect": "wipe", "by": "{by}"}}"#)));
        assert!(warnings.is_empty(), "{by}: {warnings:?}");
        let t = timing(&slides[0]);
        assert_eq!(all(t, "presetID").len(), steps, "{by}");
        // Every step waits for a click of its own.
        assert_eq!(t.matches("clickEffect").count(), steps, "{by}");
        assert!(
            t.contains(&format!(r#"<a:bldChart bld="{build}"/>"#)),
            "{by}"
        );
        assert!(t.contains(
            r#"<p:graphicEl><a:chart seriesIdx="-3" categoryIdx="-3" bldStep="gridLegend"/></p:graphicEl>"#
        ));
        let (s, c, step) = first;
        assert!(
            t.contains(&format!(
                r#"<a:chart seriesIdx="{s}" categoryIdx="{c}" bldStep="{step}"/>"#
            )),
            "{by}"
        );
    }
    // The second point is the next of the series, or the other series.
    let order = |by: &str| {
        let (slides, _) = make(&chart(&format!(r#"{{"effect": "fade", "by": "{by}"}}"#)));
        let t = timing(&slides[0]);
        let mut seen: Vec<(String, String)> = all(t, "seriesIdx")
            .into_iter()
            .zip(all(t, "categoryIdx"))
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect();
        seen.dedup();
        seen[2].clone()
    };
    assert_eq!(order("series_point"), ("0".into(), "1".into()));
    assert_eq!(order("category_point"), ("1".into(), "0".into()));

    // The axes may be there from the start.
    let (slides, _) = make(&chart(
        r#"{"effect": "wipe", "by": "series", "axes": false}"#,
    ));
    let t = timing(&slides[0]);
    assert!(!t.contains("gridLegend"));
    assert!(t.contains(r#"<a:bldChart bld="series" animBg="0"/>"#));
    assert_eq!(all(t, "presetID").len(), 2);

    // With a whole slide that is built up it does the same.
    let (slides, warnings) = make(
        r#"{"kheru": 1, "slides": [{"title": "T", "build": {"effect": "wipe", "by": "series"},
            "chart": {"kind": "column", "categories": ["a", "b"], "alt": "Columns",
                "series": [{"name": "s", "values": [1, 2]}, {"name": "t", "values": [2, 1]}]}}]}"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(timing(&slides[0]).contains(r#"bldStep="series""#));
}

#[test]
fn text_comes_word_by_word_or_letter_by_letter() {
    let text = |animate: &str| {
        let (slides, warnings) = make(&slide(&format!(
            r#"{{"type": "text", "name": "A", "x": 60, "y": 160, "width": 400, "height": 80,
                "content": ["One two", "three"], "animate": [{animate}, {{"effect": "spin", "start": "after"}}]}}"#
        )));
        assert!(warnings.is_empty(), "{animate}: {warnings:?}");
        timing(&slides[0]).to_owned()
    };
    // Three words: two tenths of half a second more than one.
    let t = text(r#"{"effect": "fade", "text": "word"}"#);
    assert!(t.contains(
        r#"</p:stCondLst><p:iterate type="wd"><p:tmPct val="10000"/></p:iterate><p:childTnLst>"#
    ));
    assert!(t.contains(r#"<p:cond delay="600"/>"#), "{t}");
    // Eleven letters; spaces do not count.
    let t = text(r#"{"effect": "appear", "text": "letter", "gap": 0.1}"#);
    assert!(t.contains(r#"<p:iterate type="lt"><p:tmAbs val="100"/></p:iterate>"#));
    assert!(t.contains(r#"<p:cond delay="1000"/>"#), "{t}");
    // Without a gap an effect that takes no time has one of its own.
    let t = text(r#"{"effect": "appear", "text": "letter"}"#);
    assert!(t.contains(r#"<p:tmAbs val="50"/>"#));
    // Paragraph by paragraph, each letter by letter.
    let t = text(r#"{"effect": "fade", "by": "paragraph", "text": "letter"}"#);
    assert_eq!(t.matches("<p:iterate ").count(), 2);
    assert_eq!(t.matches("<p:pRg ").count(), 2 * 2);
}

#[test]
fn what_is_over_is_hidden_or_dimmed() {
    let (slides, warnings) = make(&slide(&format!(
        "{},{},{}",
        boxed("A", r#"{"effect": "fade", "afterwards": "hide"}"#),
        boxed("B", r#"{"effect": "fade", "afterwards": "accent3"}"#),
        boxed("C", r#"{"effect": "fade", "afterwards": "subtle"}"#),
    )));
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    assert_eq!(t.matches("<p:subTnLst>").count(), 3);
    assert_eq!(t.matches(r#"masterRel="nextClick""#).count(), 3);
    assert!(t.contains(r#"<p:to><p:strVal val="hidden"/></p:to></p:set></p:subTnLst>"#));
    assert!(t.contains(r#"<p:to><a:schemeClr val="accent3"/></p:to></p:animClr></p:subTnLst>"#));
    // PowerPoint knows no see-through colour here: it is worked out.
    assert!(!t.contains("a:alpha"));
    assert!(t.contains("<a:srgbClr "));
}

#[test]
fn a_click_on_an_element_starts_effects() {
    let shape = |name: &str, x: u32, more: &str| {
        format!(
            r#"{{"type": "shape", "name": "{name}", "content": "x", "x": {x}, "y": 200, "width": 100, "height": 60{more}}}"#
        )
    };
    let json = slide(&format!(
        "{},{},{}",
        shape("button", 60, ""),
        shape(
            "A",
            200,
            r#", "animate": [{"effect": "fade", "on": "button"}, {"effect": "spin", "on": "button", "start": "after"},
                {"effect": "fade_out", "on": "button"}]"#
        ),
        shape("B", 340, r#", "animate": "zoom""#),
    ));
    let (slides, warnings) = make(&json);
    assert!(warnings.is_empty(), "{warnings:?}");
    let t = timing(&slides[0]);
    let (main, own) = t.split_once("interactiveSeq").expect("a sequence");
    // The slide itself plays only the zoom.
    assert_eq!(all(main, "presetID"), ["53"]);
    assert_eq!(all(own, "presetID"), ["10", "8", "10"]);
    assert_eq!(own.matches("clickEffect").count(), 2);
    let button = id_of(&slides[0], "button");
    let on = format!(
        r#"<p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="{button}"/></p:tgtEl></p:cond>"#
    );
    assert_eq!(own.matches(&on).count(), 2);
    let ids: Vec<u32> = all(t, "id").iter().map(|i| i.parse().unwrap()).collect();
    assert_eq!(ids, (1..=ids.len() as u32).collect::<Vec<_>>());

    // A slide on which only clicks on elements play something.
    let (slides, _) = make(&slide(&format!(
        "{},{}",
        shape("button", 60, ""),
        shape(
            "A",
            200,
            r#", "animate": {"effect": "fade", "on": "button"}"#
        )
    )));
    assert!(!timing(&slides[0]).contains("mainSeq"));

    // What cannot be clicked on is said.
    let wrong = |elements: String| problems(&slide(&elements))[0].clone();
    let p = wrong(format!(
        "{},{}",
        shape("button", 60, ""),
        shape(
            "A",
            200,
            r#", "animate": {"effect": "fade", "on": "buton"}"#
        )
    ));
    assert_eq!(p.path, "/slides/0/elements/1/animate/on");
    assert_eq!(p.hint.as_deref(), Some("did you mean \"button\"?"));
    let p = wrong(format!(
        r#"{{"type": "cards", "name": "cs", "x": 400, "y": 160, "width": 400, "height": 200,
            "items": [{{"title": "a"}}, {{"title": "b"}}]}},{}"#,
        shape("A", 60, r#", "animate": {"effect": "fade", "on": "cs"}"#)
    ));
    assert!(p.message.contains("several shapes"), "{}", p.message);
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "T", "bullets": ["a"], "build": {"effect": "fade", "on": "x"}}]}"#,
    );
    assert_eq!(p[0].path, "/slides/0/build/on");
}

#[test]
fn what_an_effect_cannot_do_is_said() {
    for (animate, path, words) in [
        (
            r#"{"effect": "fade", "color": "accent1"}"#,
            "/color",
            "not used",
        ),
        (
            r#"{"effect": "fade", "direction": "in"}"#,
            "/direction",
            "not used",
        ),
        (
            r#"{"effect": "fade_out", "afterwards": "hide"}"#,
            "/afterwards",
            "not used",
        ),
        (r#"{"effect": "fade", "gap": 0.1}"#, "/gap", "as a whole"),
        (
            r#"{"effect": "fade", "by": "series"}"#,
            "/by",
            "only a chart",
        ),
        (
            r#"{"effect": "fade", "axes": false}"#,
            "/axes",
            "step by step",
        ),
        (r#""line_color""#, "", "nothing"),
    ] {
        let (_, warnings) = make(&slide(&boxed("A", animate)));
        let at = format!("/slides/0/elements/0/animate{path}");
        assert!(
            warnings
                .iter()
                .any(|w| w.path == at && w.message.contains(words)),
            "{animate}: {warnings:?}"
        );
    }
    let long = problems(&slide(&boxed(
        "A",
        r#"{"effect": "fade", "text": "letter", "gap": 4000}"#,
    )));
    assert_eq!(long.len(), 1);
}

#[test]
fn an_effect_started_by_a_click_is_nothing_a_line_can_join() {
    // Without a description the line only joins what comes before it; what a
    // click on an element does may never come.
    let deck = |animate: &str| {
        slide(&format!(
            r#"{{"type": "shape", "name": "A", "content": "x", "x": 60, "y": 200, "width": 100, "height": 60{animate}}},
               {{"type": "line", "from": [60, 300], "to": [160, 300]}},
               {{"type": "shape", "name": "B", "content": "x", "x": 260, "y": 200, "width": 100, "height": 60}}"#
        ))
        .replace(r#""title": "T","#, r#""title": "T", "build": "fade","#)
    };
    let (slides, _) = make(&deck(r#", "animate": {"effect": "fade_out", "on": "B"}"#));
    let timeline = timing(&slides[0]);
    assert!(!timeline.contains("onBegin"), "{timeline}");
    let kinds = all(timeline, "nodeType");
    let first = kinds.iter().find(|k| k.ends_with("Effect"));
    assert_eq!(first, Some(&"clickEffect"));
}

#[test]
fn an_element_that_can_never_come_is_told() {
    let on = |name: &str| format!(r#"{{"effect": "fade", "on": "{name}"}}"#);
    let told = |boxes: &[String]| -> Vec<String> {
        make(&slide(&boxes.join(", ")))
            .1
            .into_iter()
            .filter(|w| w.message.contains("never comes"))
            .map(|w| w.path)
            .collect()
    };
    let at = |i: usize| format!("/slides/0/elements/{i}/animate/on");
    assert_eq!(told(&[boxed("A", &on("A"))]), [at(0)]);
    assert_eq!(
        told(&[boxed("A", &on("B")), boxed("B", &on("A"))]),
        [at(0), at(1)]
    );
    // One that comes by itself starts the chain.
    let none: Vec<String> = Vec::new();
    assert_eq!(
        told(&[
            boxed("A", &on("B")),
            boxed("B", &on("C")),
            boxed("C", r#""fade""#)
        ]),
        none
    );
    // One that leaves was there before.
    assert_eq!(
        told(&[boxed(
            "A",
            r#"[{"effect": "fade_out", "on": "A"}, {"effect": "fade", "on": "A"}]"#
        )]),
        none
    );
}

#[test]
fn words_that_take_too_long_are_told_once_where_the_time_is_given() {
    let found = problems(
        r#"{"kheru": 1, "slides": [{"title": "T", "bullets": ["a b c", "d e f"],
            "build": {"effect": "fade", "text": "letter", "gap": 3600}}]}"#,
    );
    let paths: Vec<_> = found.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(paths, ["/slides/0/build/gap"]);
    let found = problems(&slide(
        &boxed(
            "A",
            r#"["fade", {"effect": "spin", "text": "letter", "gap": 3600}]"#,
        )
        .replace(r#""content": "x""#, r#""content": "a b c""#),
    ));
    let paths: Vec<_> = found.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(paths, ["/slides/0/elements/0/animate/1/gap"]);
}

/// A short WAV file.
fn wav(level: u8) -> Vec<u8> {
    let data = [level; 80];
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    for half in [1u16, 1] {
        out.extend(half.to_le_bytes());
    }
    out.extend(8000u32.to_le_bytes());
    out.extend(8000u32.to_le_bytes());
    for half in [1u16, 8] {
        out.extend(half.to_le_bytes());
    }
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

fn sounds() -> Assets {
    Assets::from([
        ("a/ding.wav".to_owned(), wav(100)),
        ("rain.wav".to_owned(), wav(200)),
        (
            "chime.mp3".to_owned(),
            include_bytes!("../../../examples/chime.mp3").to_vec(),
        ),
    ])
}

const HEARD: &str = r#"{"kheru": 1, "slides": [
    {"layout": "title_only", "title": "A", "transition": {"kind": "push", "sound": "a/ding.wav"}, "elements": [
        {"type": "shape", "name": "Box", "x": 100, "y": 200, "width": 100, "height": 100,
         "animate": {"effect": "fade", "sound": "rain.wav", "afterwards": "hide"}}]},
    {"title": "B", "transition": {"kind": "cube", "sound": {"src": "rain.wav", "repeat": true}}},
    {"title": "C", "transition": {"kind": "none", "sound": {"stop": true}}}]}"#;

#[test]
fn transitions_and_effects_are_heard() {
    let out = render(HEARD.as_bytes(), &sounds(), &Limits::default()).unwrap();
    let pkg = sound(&out.pptx);
    let slide = |n: usize| text(&pkg, &format!("/ppt/slides/slide{n}.xml"));
    let one = slide(1);
    assert!(one.contains("<p:sndAc><p:stSnd><p:snd r:embed=\""), "{one}");
    assert!(one.contains("name=\"ding.wav\"/></p:stSnd></p:sndAc></p:transition>"));
    assert_eq!(one.matches("<p:subTnLst>").count(), 1);
    assert_eq!(one.matches("<p:sndTgt r:embed=").count(), 1);
    // In both forms, for programs that do not know the newer one.
    assert_eq!(slide(2).matches("<p:stSnd loop=\"1\">").count(), 2);
    assert!(slide(3).contains("<p:sndAc><p:endSnd/></p:sndAc>"));
    // Each sound is stored once.
    assert_eq!(pkg.names().filter(|n| n.ends_with(".wav")).count(), 2);
}

#[test]
fn shapes_that_come_together_are_heard_once() {
    let doc = r#"{"kheru": 1, "slides": [{"layout": "title_only", "title": "A", "elements": [
        {"type": "cards", "x": 60, "y": 150, "width": 800, "height": 200, "items": [{"title": "A"}, {"title": "B"}],
         "animate": {"effect": "fade", "sound": "rain.wav"BY}}]}]}"#;
    for (by, n) in [("", 1), (r#", "by": "item""#, 2)] {
        let out = render(
            doc.replace("BY", by).as_bytes(),
            &sounds(),
            &Limits::default(),
        );
        let out = out.unwrap_or_else(|f| panic!("{f}"));
        let xml = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
        assert_eq!(xml.matches("<p:sndTgt").count(), n, "{by}");
    }
}

#[test]
fn sounds_that_cannot_be_are_refused() {
    for (what, at) in [
        (r#""chime.mp3""#, "/slides/0/transition/sound"),
        (r#""gone.wav""#, "/slides/0/transition/sound"),
        (r#"{"repeat": true}"#, "/slides/0/transition/sound"),
        (
            r#"{"src": "rain.wav", "stop": true}"#,
            "/slides/0/transition/sound",
        ),
    ] {
        let doc = format!(
            r#"{{"kheru": 1, "slides": [{{"title": "A", "transition": {{"kind": "fade", "sound": {what}}}}}]}}"#
        );
        let f = check(doc.as_bytes(), &sounds(), &Limits::default()).unwrap_err();
        assert_eq!(f.problems[0].path, at, "{what}: {f}");
    }
}

#[test]
fn sounds_change_in_a_file() {
    let mut files = sounds();
    let before = render(HEARD.as_bytes(), &files, &Limits::default()).unwrap();
    files.insert("a.pptx".into(), before.pptx);
    let edit = |changes: &str| {
        let doc = format!(r#"{{"kheru": 1, "edit": "a.pptx", "changes": [{changes}]}}"#);
        render(doc.as_bytes(), &files, &Limits::default()).unwrap_or_else(|f| panic!("{f}"))
    };
    let out = edit(
        r#"{"slide": 1, "still": true, "transition": {"kind": "fade", "sound": "rain.wav"},
            "animate": {"Box": {"effect": "zoom", "sound": "rain.wav"}}}"#,
    );
    let pkg = sound(&out.pptx);
    let xml = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(!xml.contains("ding.wav"));
    assert_eq!(xml.matches("name=\"rain.wav\"").count(), 2);
    // Nothing is heard any more, and nothing of it stays.
    let out = edit(r#"{"still": true, "transition": "none"}"#);
    let pkg = sound(&out.pptx);
    assert_eq!(pkg.names().filter(|n| n.ends_with(".wav")).count(), 0);
}

#[test]
fn every_effect_does_something() {
    use kheru::motion::EffectKind;
    for &word in EffectKind::WORDS {
        if matches!(word, "play" | "pause" | "stop") {
            continue;
        }
        let more = match word {
            "move" => r#", "path": "heart""#,
            "font" => r#", "font": "Georgia""#,
            _ => "",
        };
        // With an outline, so that "line_color" has something to change.
        let element = boxed("A", &format!(r#"{{"effect": "{word}"{more}}}"#)).replacen(
            r#""content": "x""#,
            r#""content": "x", "stroke": {"paint": "text", "thickness": 2}"#,
            1,
        );
        let (slides, warnings) = make(&slide(&element));
        assert!(warnings.is_empty(), "{word}: {warnings:?}");
        let xml = &slides[0];
        let from = xml.find("presetClass").unwrap_or_else(|| panic!("{word}"));
        let steps = &xml[from..];
        assert!(steps.contains("<p:cBhvr"), "{word}: {steps}");
        assert!(!xml.contains("presetID=\"0\""), "{word}");
        // What leaves is gone at the end, what comes is there.
        let gone = steps.contains("val=\"hidden\"");
        let leaves = word.ends_with("_out") || word == "disappear";
        assert_eq!(gone, leaves, "{word}");
    }
}

#[test]
fn rarer_effects_keep_their_proportions() {
    let of = |more: &str| {
        let (slides, _) = make(&slide(&boxed(
            "A",
            &format!(r#"{{"effect": "boomerang"{more}}}"#),
        )));
        slides[0].clone()
    };
    assert!(of("").contains(r#"delay="500""#));
    let slow = of(r#", "duration": 3"#);
    assert!(
        slow.contains(r#"delay="1500""#) && slow.contains(r#"dur="3000""#),
        "{slow}"
    );
}

#[test]
fn ready_made_ways_grow() {
    let of = |more: &str| {
        let (slides, _) = make(&slide(&boxed(
            "A",
            &format!(r#"{{"effect": "move", "path": "right"{more}}}"#),
        )));
        slides[0].clone()
    };
    assert!(of("").contains(r#"path="M 0 0 L 0.25 0 E""#), "{}", of(""));
    assert!(of(r#", "amount": 2"#).contains(r#"path="M 0 0 L 0.5 0 E""#));
    for (bad, at) in [
        (r#"{"effect": "move", "path": "hart"}"#, "/path"),
        (
            r#"{"effect": "move", "path": "heart", "amount": 100}"#,
            "/amount",
        ),
        (r#""font""#, ""),
        (r#"{"effect": "font", "font": ""}"#, "/font"),
    ] {
        let found = problems(&slide(&boxed("A", bad)));
        assert_eq!(found.len(), 1, "{bad}: {found:?}");
        assert!(found[0].path.ends_with(at), "{bad}: {found:?}");
    }
}
