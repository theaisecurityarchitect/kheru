//! Sound and video: elements, how they start, and what is refused.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Problem, check, render};
use kheru_ooxml::image::to_base64;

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
    files.insert(
        "colours-en.vtt".into(),
        include_bytes!("../../../examples/colours-en.vtt").to_vec(),
    );
    files.insert(
        "colours-de.srt".into(),
        include_bytes!("../../../examples/colours-de.srt").to_vec(),
    );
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

#[test]
fn names_kheru_uses_itself_cannot_be_reached() {
    let film = r#"{"type": "video", "src": "film.mp4", "alt": "a"}, {"type": "audio", "src": "chime.mp3", "alt": "b"}"#;
    for name in [
        "clip\\u0000chime.mp3",
        "film\\u0000960x540",
        "film 960x540",
        "film.mp4\\u0000",
    ] {
        let found = refused(&format!(
            r#"{film}, {{"type": "picture", "src": "{name}", "alt": "c"}}"#
        ));
        assert!(
            found.iter().any(|p| p.message.contains("no file named")),
            "{name}: {found:?}"
        );
    }
}

/// Where each shape first stands in the timeline, by its name.
fn turns(xml: &str, names: &[&str]) -> Vec<usize> {
    let timing = &xml[xml.find("<p:timing").expect("a timeline")..];
    names
        .iter()
        .map(|name| {
            let at = xml.find(&format!("name=\"{name}\"")).expect(name);
            let id = xml[..at].rsplit("id=\"").next().unwrap();
            let id = id.split('"').next().unwrap();
            timing.find(&format!("spid=\"{id}\"")).expect(name)
        })
        .collect()
}

#[test]
fn clips_play_where_they_stand_in_the_json() {
    let text = r#"{"type": "text", "name": "first", "content": "one", "animate": "fade"}"#;
    for clip in [
        r#"{"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "after", "name": "then"}"#,
        r#"{"type": "video", "src": "film.mp4", "alt": "a", "x": 600, "y": 300, "width": 200, "start": "after", "name": "then"}"#,
    ] {
        let (xml, _) = make(&format!("{text}, {clip}"), "");
        let at = turns(&xml, &["first", "then"]);
        assert!(at[0] < at[1], "{clip}");
        let (xml, _) = make(&format!("{clip}, {text}"), "");
        let at = turns(&xml, &["first", "then"]);
        assert!(at[1] < at[0], "{clip}");
    }
    let (xml, _) = make(
        r#""one", "two", {"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "after", "name": "then"}"#,
        r#", "build": "fade""#,
    );
    let timing = &xml[xml.find("<p:timing").unwrap()..];
    assert!(timing.find("p:animEffect").unwrap() < timing.find("playFrom").unwrap());
}

#[test]
fn what_follows_a_hidden_sound_waits_for_it() {
    let next =
        r#"{"type": "text", "content": "x", "animate": {"effect": "fade", "start": "after"}}"#;
    let sound = |more: &str| {
        format!(
            r#"{{"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "after"{more}}}, {next}"#
        )
    };
    let (xml, warnings) = make(&sound(""), "");
    assert!(warnings.is_empty(), "{warnings:?}");
    let delays: Vec<&str> = xml
        .split("<p:cond delay=\"")
        .skip(1)
        .filter_map(|p| p.split('"').next())
        .collect();
    assert!(
        delays
            .iter()
            .any(|d| d.parse::<u32>().is_ok_and(|d| d > 1000)),
        "{delays:?}"
    );
    let (_, warnings) = make(&sound(r#", "loop": true"#), "");
    assert!(
        warnings.iter().any(|w| w.message.contains("is not known")),
        "{warnings:?}"
    );
}

#[test]
fn a_hidden_sound_has_no_place() {
    let (_, warnings) = make(
        r#"{"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "with", "x": 5, "y": 5}"#,
        "",
    );
    assert!(warnings.iter().any(|w| w.message.contains("not used")));
    let found = refused(
        r#"{"type": "audio", "src": "chime.mp3", "alt": "", "hidden": true, "start": "with", "name": "s"},
           {"type": "line", "from": "s", "to": [300, 300]}"#,
    );
    assert!(
        found.iter().any(|p| p.message.contains("not to be seen")),
        "{found:?}"
    );
    let found = refused(r#"{"type": "audio", "src": "data:audio/mpeg,abc", "alt": ""}"#);
    assert!(
        found
            .iter()
            .any(|p| p.hint.as_deref().is_some_and(|h| h.contains("data:audio"))),
        "{found:?}"
    );
}

#[test]
fn films_have_subtitles_in_several_languages() {
    const TRACK: &str = "http://schemas.microsoft.com/office/2017/04/relationships/track";
    let mut files = files();
    let vtt = "WEBVTT\n\nNOTE by SECRET\n\n00:01.000 --> 00:02.000\nHi";
    files.insert("en.vtt".into(), vtt.into());
    let srt = "1\n00:00:01,000 --> 00:00:02,000\nHallo\n";
    files.insert("de.srt".into(), srt.into());
    let film = r#"{"type": "video", "src": "film.mp4", "alt": "C",
        "subtitles": [{"src": "en.vtt"}, {"src": "de.srt", "lang": "de-AT"}]}"#;
    let json = format!(
        r#"{{"kheru": 1, "lang": "en", "slides": [{{"title": "Both", "left": {film}, "right": {film}}}, {{"title": "T", "content": {film}}}]}}"#
    );
    let out = render(json.as_bytes(), &files, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(out.warnings, Vec::new());
    assert!(!out.advice.iter().any(|a| a.message.contains("subtitles")));
    let pkg = sound(&out.pptx);
    let texts = |pkg: &kheru_ooxml::opc::Package| -> Vec<String> {
        pkg.parts()
            .filter(|(_, p)| p.content_type == "text/vtt")
            .map(|(_, p)| String::from_utf8(p.data.clone()).unwrap())
            .collect()
    };
    // Each file is stored once, as WebVTT and without its comment.
    assert_eq!(
        texts(&pkg),
        [
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n",
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHallo\n"
        ]
    );
    let mut ids = std::collections::HashSet::new();
    for n in [1, 2] {
        let name = format!("/ppt/slides/slide{n}.xml");
        let xml = text(&pkg, &name);
        assert!(
            xml.contains(r#"label="English" lang="en" r:embed="#),
            "{xml}"
        );
        assert!(xml.contains(r#"label="Deutsch (AT)" lang="de-AT" r:embed="#));
        for id in xml.split("<p173:track id=\"").skip(1) {
            assert!(ids.insert(id[..38].to_owned()), "two have the same number");
        }
        let rels = pkg.rels(&name).unwrap();
        assert_eq!(rels.iter().filter(|r| r.rel_type == TRACK).count(), 2);
    }
    assert_eq!(ids.len(), 6);

    // A file that is changed keeps them, also on a slide that is copied.
    files.insert("old.pptx".into(), out.pptx);
    let change = r#"{"kheru": 1, "edit": "old.pptx", "changes": [{"slide": 2, "copy": true, "title": "New"}]}"#;
    let out = render(change.as_bytes(), &files, &Limits::default()).unwrap();
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    assert_eq!(texts(&pkg).len(), 2);
    let with = (1..=3)
        .filter(|n| {
            let rels = pkg.rels(&format!("/ppt/slides/slide{n}.xml")).unwrap();
            rels.iter().filter(|r| r.rel_type == TRACK).count() == 2
        })
        .count();
    assert_eq!(with, 3);
}

#[test]
fn subtitles_that_cannot_be_used_are_told() {
    let film = |list: &str| {
        format!(r#"{{"type": "video", "src": "film.mp4", "alt": "C", "subtitles": [{list}]}}"#)
    };
    let data = |text: &str, more: &str| {
        let data = to_base64(text.as_bytes());
        film(&format!(
            r#"{{"src": "data:text/vtt;base64,{data}"{more}}}"#
        ))
    };
    let good = "WEBVTT\n\n00:01.000 --> 00:02.000\nx";
    for (json, at, part) in [
        (film(r#"{"src": "no.vtt", "lang": "en"}"#), "/src", "no.vtt"),
        (
            film(r#"{"src": "hills.png", "lang": "en"}"#),
            "/src",
            "UTF-8",
        ),
        (data("Hello", r#", "lang": "en""#), "/src", "WEBVTT"),
        (
            data("WEBVTT\n\n00:01 --> 00:02\nx", r#", "lang": "en""#),
            "/src",
            "line 3",
        ),
        (data(good, ""), "/subtitles/0", "language"),
        (data(good, r#", "lang": "d e""#), "/lang", "language"),
    ] {
        let found = refused(&json);
        assert!(
            found
                .iter()
                .any(|p| p.path.ends_with(at) && p.message.contains(part)),
            "{part}: {found:?}"
        );
    }
    let one = format!(
        r#"{{"src": "data:text/vtt;base64,{}", "lang": "en"}}"#,
        to_base64(good.as_bytes())
    );
    let found = refused(&film(&format!("{one}, {one}")));
    assert!(found.iter().any(|p| p.message.contains("already has")));
    let found = refused(&film(&vec![one; 41].join(",")));
    assert!(found.iter().any(|p| p.message.contains("at most 40")));

    let late = "WEBVTT\n\nSTYLE\n::cue {}\n\n00:09.000 --> 00:10.000\nx";
    let (_, told) = make(&data(late, r#", "lang": "en""#), "");
    assert!(
        told.iter().any(|w| w.message.contains("9.0 seconds")),
        "{told:?}"
    );
    assert!(told.iter().any(|w| w.message.contains("left out")));
}

#[test]
fn a_film_that_is_heard_wants_subtitles() {
    let told = |more: &str| {
        let film = format!(r#"{{"type": "video", "src": "film.mp4", "alt": "C"{more}}}"#);
        let out = render(deck(&film, "").as_bytes(), &files(), &Limits::default()).unwrap();
        out.advice
            .iter()
            .any(|a| a.path.starts_with("/slides/0/content") && a.message.contains("subtitles"))
    };
    assert!(told("") && !told(r#", "muted": true"#) && !told(r#", "volume": 0"#));
}

#[test]
fn effects_start_at_bookmarks() {
    let film = r#"{"type": "video", "name": "Film", "src": "film.mp4", "muted": true, "alt": "A film", "width": 300,
        "bookmarks": [{"name": "b", "at": 1.5}, {"name": "a", "at": 0.5}]}"#;
    let halt = r#"{"type": "shape", "name": "Halt", "x": 700, "y": 400, "width": 90, "height": 40, "content": "Halt"}"#;
    let with = |effect: &str| {
        format!(
            r#", "elements": [{halt}, {{"type": "shape", "name": "Box", "x": 800, "y": 400, "width": 90, "height": 40, "content": "Box", "animate": {effect}}}]"#
        )
    };
    let (xml, warnings) = make(
        film,
        &with(r#"{"effect": "fade", "on": "Film", "bookmark": "b"}"#),
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    // In the order they are reached.
    assert!(xml.contains(r#"<p14:bmk name="a" time="500"/><p14:bmk name="b" time="1500"/>"#));
    let (new, old) = xml.split_once("<mc:Fallback>").unwrap();
    assert_eq!(new.matches("onMediaBookmark").count(), 2, "{xml}");
    // Without bookmarks the box is there from the start.
    assert!(!old.contains("p14:") && !old.contains("entr"), "{old}");
    assert!(old.contains("togglePause"));
    for (effect, what) in [
        (r#"{"effect": "fade", "on": "Film"}"#, "bookmark"),
        (
            r#"{"effect": "fade", "on": "Film", "bookmark": "c"}"#,
            "no bookmark",
        ),
        (r#"{"effect": "fade", "bookmark": "b"}"#, "which film"),
        (
            r#"{"effect": "fade", "on": "Halt", "bookmark": "b"}"#,
            "no film",
        ),
        (r#""pause""#, "this is none"),
    ] {
        let found = check(
            deck(film, &with(effect)).as_bytes(),
            &files(),
            &Limits::default(),
        );
        let found = found.unwrap_err().problems;
        let said = format!("{found:?}");
        assert!(found.len() == 1 && said.contains(what), "{effect}: {said}");
    }
    for marks in [
        r#"[{"name": "", "at": 1}]"#,
        r#"[{"name": "a", "at": 1}, {"name": "a", "at": 2}]"#,
        r#"[{"name": "a", "at": 1000}]"#,
        r#"[{"name": "a", "at": -1}]"#,
    ] {
        let film =
            format!(r#"{{"type": "video", "src": "film.mp4", "alt": "", "bookmarks": {marks}}}"#);
        assert_eq!(refused(&film).len(), 1, "{marks}");
    }
}

#[test]
fn effects_tell_a_film_what_to_do() {
    let (xml, warnings) = make(
        r#"{"type": "video", "src": "film.mp4", "muted": true, "alt": "A film", "caption": "Seen",
            "animate": ["play", {"effect": "pause", "start": "after", "delay": 1}, "stop"]}"#,
        "",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    for (what, n) in [("playFrom(0.0)", 1), ("togglePause", 2), ("\"stop\"", 1)] {
        assert_eq!(xml.matches(what).count(), n, "{what}: {xml}");
    }
}

#[test]
fn a_film_on_the_web_is_only_named() {
    let of = |web: &str| format!(r#"{{"type": "video", "web": "{web}", "alt": "A film"}}"#);
    for (web, leads) in [
        (
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=3",
            "https://www.youtube.com/embed/aqz-KE-bpKQ?feature=oembed",
        ),
        (
            "https://youtu.be/aqz-KE-bpKQ",
            "https://www.youtube.com/embed/aqz-KE-bpKQ?feature=oembed",
        ),
        (
            "https://vimeo.com/1084537/abc12",
            "https://player.vimeo.com/video/1084537?h=abc12",
        ),
        (
            "https://www.ted.com/talks/a_talk",
            "https://embed.ted.com/talks/a_talk",
        ),
    ] {
        let out = render(deck(&of(web), "").as_bytes(), &files(), &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
        let pkg = sound(&out.pptx);
        let rels = pkg.rels("/ppt/slides/slide1.xml").unwrap();
        let out_there: Vec<_> = rels.iter().filter(|r| r.external).collect();
        assert_eq!(out_there.len(), 1);
        assert_eq!(out_there[0].target, leads);
        // The file can be changed again.
        let mut files = files();
        files.insert("a.pptx".into(), out.pptx);
        let doc = r#"{"kheru": 1, "edit": "a.pptx", "changes": [{"slide": 1, "title": "New"}]}"#;
        render(doc.as_bytes(), &files, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    }
    for web in [
        "http://youtu.be/aqz-KE-bpKQ",
        "https://example.com/film.mp4",
        "https://youtube.com@example.com/watch?v=aqz-KE-bpKQ",
        "https://www.youtube.com.example.com/watch?v=aqz-KE-bpKQ",
        "https://www.youtube.com/redirect?q=x",
        "https://youtu.be/../x",
        "https://youtu.be/a%22b",
        "file:///etc/passwd",
    ] {
        let found = refused(&of(web));
        assert_eq!(found.len(), 1, "{web}: {found:?}");
        assert!(found[0].path.ends_with("/web"));
    }
    assert_eq!(refused(r#"{"type": "video", "alt": ""}"#).len(), 1);
    let both =
        r#"{"type": "video", "alt": "", "src": "film.mp4", "web": "https://youtu.be/aqz-KE-bpKQ"}"#;
    assert_eq!(refused(both).len(), 1);
    let (xml, warnings) = make(
        r#"{"type": "video", "web": "https://youtu.be/aqz-KE-bpKQ?start=9", "from": 5, "loop": true, "alt": "A film"}"#,
        "",
    );
    assert!(!xml.contains("p14:media"));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    // It ends after it begins.
    for (from, to) in [(10.0, 5.0), (5.0, 5.0), (5.0, 5.3), (0.0, 0.0)] {
        let found = refused(&format!(
            r#"{{"type": "video", "web": "https://youtu.be/aqz-KE-bpKQ", "from": {from}, "to": {to}, "alt": "A film"}}"#
        ));
        assert!(found[0].path.ends_with("/to"), "{found:?}");
    }
}

#[test]
fn bookmarks_of_a_file_start_effects() {
    let content = r#"{"type": "video", "name": "Film", "src": "film.mp4", "muted": true, "alt": "", "bookmarks": [{"name": "a", "at": 1}]}"#;
    let box_ = |n: &str, x: u32| {
        format!(
            r#"{{"type": "shape", "name": "{n}", "x": {x}, "y": 400, "width": 90, "height": 40, "content": "{n}"}}"#
        )
    };
    let more = format!(
        r#", "elements": [{}, {}]"#,
        box_("One", 600),
        box_("Two", 700)
    );
    let mut files = files();
    let mut pptx = render(deck(content, &more).as_bytes(), &files, &Limits::default())
        .unwrap()
        .pptx;
    // One after the other: the second time the timeline has two forms.
    for name in ["One", "Two"] {
        files.insert("a.pptx".into(), pptx);
        let doc = format!(
            r#"{{"kheru": 1, "edit": "a.pptx", "changes": [{{"slide": 1, "animate": {{"{name}": {{"effect": "fade", "on": "Film", "bookmark": "a"}}}}}}]}}"#
        );
        pptx = render(doc.as_bytes(), &files, &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"))
            .pptx;
    }
    let xml = text(&sound(&pptx), "/ppt/slides/slide1.xml");
    let (new, old) = xml.split_once("Fallback").unwrap();
    assert_eq!(new.matches("presetClass=\"entr\"").count(), 2);
    assert!(!old.contains("entr") && !old.contains("bmkTgt"));
    assert_eq!(xml.matches("<mc:Choice").count(), 1);
}
