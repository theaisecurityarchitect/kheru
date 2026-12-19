//! Sound and video: elements, how they start, and what is refused.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};

fn files() -> Assets {
    let mut files = Assets::new();
    for (name, data) in [
        (
            "film.mp4",
            &include_bytes!("../../../examples/colours.mp4")[..],
        ),
        (
            "chime.mp3",
            &include_bytes!("../../../examples/chime.mp3")[..],
        ),
        (
            "still.jpg",
            &include_bytes!("../../../examples/colours.jpg")[..],
        ),
        (
            "hills.png",
            &include_bytes!("../../../examples/hills.png")[..],
        ),
    ] {
        files.insert(name.to_owned(), data.to_vec());
    }
    files
}

fn deck(content: &str, more: &str) -> String {
    format!(r#"{{"kheru": 1, "slides": [{{"title": "T", "content": [{content}]{more}}}]}}"#)
}

fn make(content: &str, more: &str) -> (String, Vec<Problem>) {
    let out = render(deck(content, more).as_bytes(), &files(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    (text(&pkg, "/ppt/slides/slide1.xml"), out.warnings)
}

fn refused(content: &str) -> Vec<Problem> {
    check(deck(content, "").as_bytes(), &files(), &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

#[test]
fn the_example_renders_without_warnings() {
    let mut files = files();
    let film = files["film.mp4"].clone();
    files.insert("colours.mp4".into(), film);
    let still = files["still.jpg"].clone();
    files.insert("colours.jpg".into(), still);
    let json = include_str!("../../../examples/media.json");
    let out = render(json.as_bytes(), &files, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    // Each file is stored once, however often it plays; beside them the
    // still and the pictures Kheru drew: the film and two loudspeakers.
    let stored = |end: &str| {
        pkg.names()
            .filter(|n| n.starts_with("/ppt/media/") && n.ends_with(end))
            .count()
    };
    assert_eq!((stored(".mp4"), stored(".mp3"), stored(".png")), (1, 1, 3));
}

#[test]
fn a_film_plays_when_it_is_clicked_on() {
    let (xml, warnings) = make(
        r#"{"type": "video", "src": "film.mp4", "alt": "Colours"}"#,
        "",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(xml.contains("<a:videoFile r:link=") && xml.contains("<p14:media "));
    assert!(xml.contains(r#"action="ppaction://media""#));
    assert!(xml.contains(r#"nodeType="interactiveSeq""#) && xml.contains("togglePause"));
    assert!(!xml.contains("mainSeq"));
    assert!(xml.contains(r#"<p:cMediaNode vol="80000"><p:cTn "#));
}

#[test]
fn a_film_can_start_by_itself_and_in_part() {
    let (xml, _) = make(
        r#"{"type": "video", "src": "film.mp4", "alt": "C", "start": "after", "from": 1, "to": 4,
            "fade_in": 0.5, "loop": true, "muted": true, "full_screen": true, "rewind": true}"#,
        "",
    );
    let trim = xml.find("<p14:trim st=\"1000\" end=\"").expect("a trim");
    let end: u32 = xml[trim + 25..].split('"').next().unwrap().parse().unwrap();
    // Six seconds, of which the last two are left out.
    assert!((1900..2200).contains(&end), "{end}");
    assert!(xml.contains(r#"<p14:fade in="500"/>"#));
    assert!(xml.contains(
        r#"presetClass="mediacall" presetSubtype="0" fill="hold" nodeType="afterEffect""#
    ));
    assert!(xml.contains(r#"<p:video fullScrn="1"><p:cMediaNode vol="80000" mute="1">"#));
    assert!(xml.contains(r#"repeatCount="indefinite" fill="remove" display="0""#));
}

#[test]
fn sounds_go_on_over_slides_unseen() {
    let (xml, warnings) = make(
        r#""Text", {"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "with",
            "slides": "all", "volume": 25.5}"#,
        "",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(xml.contains("<a:audioFile r:link="));
    assert!(
        xml.contains(r#"<p:audio><p:cMediaNode vol="25500" numSld="999" showWhenStopped="0">"#)
    );
    assert!(xml.contains("onStopAudio") && !xml.contains("interactiveSeq"));
    // It lies above the slide.
    assert!(xml.contains(r#"<a:off x="0" y="-"#));
}

#[test]
fn a_film_comes_before_it_plays() {
    let (xml, _) = make(
        r#""One", {"type": "video", "src": "film.mp4", "alt": "C", "start": "after"}"#,
        r#", "build": "fade""#,
    );
    let comes = xml.rfind(r#"presetClass="entr""#).unwrap();
    let plays = xml.find(r#"presetClass="mediacall""#).unwrap();
    assert!(comes < plays);
}

#[test]
fn what_does_not_fit_is_said() {
    for (content, at, says) in [
        (
            r#"{"type": "video", "src": "chime.mp3"}"#,
            "/src",
            "sound only",
        ),
        (r#"{"type": "audio", "src": "film.mp4"}"#, "/src", "film"),
        (
            r#"{"type": "video", "src": "hills.png"}"#,
            "/src",
            "not a sound or video file",
        ),
        (r#"{"type": "video", "src": "gone.mp4"}"#, "/src", "no file"),
        (
            r#"{"type": "video", "src": "film.mp4", "from": 5, "to": 2}"#,
            "/from",
            "nothing is left",
        ),
        (
            r#"{"type": "video", "src": "film.mp4", "from": 60}"#,
            "/from",
            "nothing is left",
        ),
        (
            r#"{"type": "video", "src": "film.mp4", "volume": 140}"#,
            "/volume",
            "0 to 100",
        ),
        (
            r#"{"type": "audio", "src": "chime.mp3", "fade_in": 2, "fade_out": 2}"#,
            "/fade_in",
            "longer",
        ),
        (
            r#"{"type": "audio", "src": "chime.mp3", "slides": 0}"#,
            "/slides",
            "number of slides",
        ),
        (
            r#"{"type": "group", "elements": [{"type": "audio", "src": "chime.mp3"}]}"#,
            "/elements/0",
            "group",
        ),
    ] {
        let problems = refused(content);
        assert!(
            problems
                .iter()
                .any(|p| p.path.ends_with(at) && p.message.contains(says)),
            "{content}: {problems:?}"
        );
    }
}

#[test]
fn limits_hold_for_clips() {
    let limits = Limits {
        max_clip_bytes: 1000,
        ..Limits::default()
    };
    let json = deck(r#"{"type": "video", "src": "film.mp4"}"#, "");
    let failure = check(json.as_bytes(), &files(), &limits).err().unwrap();
    assert!(failure.to_string().contains("at most 1000 bytes"));
}

#[test]
fn a_film_survives_a_change_of_the_file() {
    let json = deck(r#"{"type": "video", "src": "film.mp4", "alt": "C"}"#, "");
    let first = render(json.as_bytes(), &files(), &Limits::default()).unwrap();
    let mut with = files();
    with.insert("deck.pptx".into(), first.pptx);
    let change = r#"{"kheru": 1, "edit": "deck.pptx",
        "changes": [{"slide": 1, "title": "New"},
                    {"add": {"title": "More", "content": [{"type": "audio", "src": "chime.mp3", "alt": "c"}]}}]}"#;
    let out =
        render(change.as_bytes(), &with, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    let slide = text(&pkg, "/ppt/slides/slide1.xml");
    assert!(slide.contains("New") && slide.contains("togglePause"));
    assert!(text(&pkg, "/ppt/slides/slide2.xml").contains("<a:audioFile"));
    for name in ["/ppt/media/media1.mp4", "/ppt/media/media1.mp3"] {
        assert!(pkg.contains(name), "{name}");
    }
}
