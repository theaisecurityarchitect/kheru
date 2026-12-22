//! What an attacker would try, from the outside: see docs/THREAT-MODEL.md.

mod common;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, Limits, check, render};
use kheru_ooxml::image::{solid_png, to_base64};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kheru-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn kheru(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kheru"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn the_program_prints_no_signs_that_steer_or_hide() {
    let dir = dir("messages");
    let odd = "\u{1b}]0;x\u{7}\r\nerror: fake\u{202e}\u{200b}\u{2028}\u{feff}\u{85}\u{e0041}";
    let quoted = serde_json::to_string(odd).unwrap();
    for (number, json) in [
        format!(r#"{{"kheru": 1, "slides": [{{"title": "T", {quoted}: 1}}]}}"#),
        format!(
            r#"{{"kheru": 1, "theme": {quoted}, "slides": [{{"title": "T", "layout": {quoted}}}]}}"#
        ),
        format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "elements": [{{"type": {quoted}}}, {{"type": "picture", "src": {quoted}, "name": {quoted}}}]}}]}}"#
        ),
        format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "equation": {quoted}}}]}}"#
        ),
        format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {{"type": "diagram", "source": {quoted}}}}}]}}"#
        ),
        format!(r#"{{"kheru": 1, "template": {quoted}, "slides": []}}"#),
        format!("{{\"kheru\": 1, {odd}"),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("{number}.json");
        fs::write(dir.join(&name), json).unwrap();
        let out = kheru(&dir, &["check", &name]);
        let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        assert!(matches!(out.status.code(), Some(0 | 1)), "{json}: {said}");
        assert!(!said.trim().is_empty());
        for line in said.lines() {
            assert!(!line.chars().any(kheru::steers), "{line:?}");
            assert!(!line.starts_with("error: fake"), "{said}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn printed_sources_hold_no_signs_that_steer_or_hide() {
    let dir = dir("sources");
    let source = "flowchart LR\n A[\"x\u{202e}y\u{200b}\u{e0041}\"] --> B";
    let doc = serde_json::json!({"kheru": 1, "slides": [{"title": "T", "diagram": source}]});
    fs::write(dir.join("a.json"), doc.to_string()).unwrap();
    let made = kheru(&dir, &["render", "a.json", "-o", "a.pptx"]);
    assert!(made.status.success(), "{made:?}");
    let out = kheru(&dir, &["diagrams", "a.pptx"]);
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(
        !said.lines().any(|l| l.chars().any(kheru::steers)),
        "{said:?}"
    );
    let list: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(list[0]["source"], source);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn links_do_not_lead_out_of_the_directory() {
    let dir = dir("links");
    let inside = dir.join("in");
    fs::create_dir_all(dir.join("out")).unwrap();
    fs::create_dir_all(&inside).unwrap();
    fs::write(dir.join("out/secret.png"), solid_png(4, 4, [1, 2, 3, 255])).unwrap();
    fs::write(inside.join("own.png"), solid_png(4, 4, [9, 2, 3, 255])).unwrap();
    std::os::unix::fs::symlink(dir.join("out/secret.png"), inside.join("link.png")).unwrap();
    std::os::unix::fs::symlink(dir.join("out"), inside.join("way")).unwrap();
    let whole = dir.join("out/secret.png");
    for (name, found) in [
        ("own.png", true),
        ("link.png", false),
        ("way/secret.png", false),
        ("../out/secret.png", false),
        (whole.to_str().unwrap(), false),
        ("file:///etc/passwd", false),
    ] {
        let json = serde_json::json!({"kheru": 1, "slides": [{"title": "T",
            "content": {"type": "picture", "src": name, "alt": "A"}}]});
        fs::write(inside.join("a.json"), json.to_string()).unwrap();
        let out = kheru(&inside, &["check", "a.json"]);
        assert_eq!(out.status.success(), found, "{name}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// One file of every kind that can carry notes, with a word in them.
fn noted() -> Vec<(&'static str, Vec<u8>)> {
    let part = |marker: u8, body: &[u8]| {
        [
            &[0xFF, marker][..],
            &(body.len() as u16 + 2).to_be_bytes(),
            body,
        ]
        .concat()
    };
    let jpeg = [
        &[0xFF, 0xD8][..],
        &part(0xE1, b"Exif\0\0SECRET"),
        &part(0xFE, b"SECRET"),
        &part(0xC0, &[8, 0, 9, 0, 9, 1, 1, 0x11, 0]),
        &part(0xDA, &[1, 1, 0, 0, 63, 0]),
        &[1, 2, 0xFF, 0xD9],
        b"SECRET",
    ]
    .concat();
    let png = solid_png(9, 9, [1, 2, 3, 255]);
    let png = [
        &png[..33],
        b"\0\0\0\x06tEXtSECRETcrc!",
        &png[33..],
        b"SECRET",
    ]
    .concat();
    let gif = b"GIF89a\x09\0\x09\0\x80\0\0abcdef\x21\xFE\x06SECRET\0\x2C\0\0\0\0\x09\0\x09\0\0\x02\x02\x44\x01\0\x3BSECRET".to_vec();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:i="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 9 9" i:docname="SECRET"><!-- SECRET --><metadata>SECRET</metadata><image width="9" height="9" href="data:image/jpeg;base64,{}"/></svg>"#,
        to_base64(&jpeg)
    );
    vec![
        ("a.jpg", jpeg),
        ("a.png", png),
        ("a.gif", gif),
        ("a.svg", svg.into_bytes()),
    ]
}

fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat()
}

/// A track that holds one sample, which lies at this place of the file.
/// `address` is where its data lies if not in the file.
fn track(kind: &[u8; 4], (at, long): (u32, u32), address: &[u8]) -> Vec<u8> {
    let words = |w: &[u32]| w.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
    let mut tkhd = vec![0; 84];
    tkhd[40..44].copy_from_slice(&0x10000u32.to_be_bytes());
    tkhd[76..80].copy_from_slice(&(640u32 << 16).to_be_bytes());
    tkhd[80..84].copy_from_slice(&(360u32 << 16).to_be_bytes());
    let local = u32::from(address.is_empty()).to_be_bytes();
    let url = boxed(b"url ", &[&local[..], address].concat());
    let stbl = [
        boxed(
            b"stsd",
            &[&words(&[0, 1])[..], &boxed(b"avc1", &[0; 78])].concat(),
        ),
        boxed(b"stsz", &words(&[0, long, 1])),
        boxed(b"stsc", &words(&[0, 1, 1, 1, 1])),
        boxed(b"stco", &words(&[0, 1, at])),
    ];
    let minf = [
        boxed(
            b"dinf",
            &boxed(b"dref", &[&words(&[0, 1])[..], &url].concat()),
        ),
        boxed(b"stbl", &stbl.concat()),
    ];
    let hdlr = [&[0; 8][..], kind, &[0; 12], b"SECRET\0"].concat();
    let mdia = [boxed(b"hdlr", &hdlr), boxed(b"minf", &minf.concat())];
    let trak = [boxed(b"tkhd", &tkhd), boxed(b"mdia", &mdia.concat())];
    boxed(b"trak", &trak.concat())
}

fn film(more: &[u8]) -> Vec<u8> {
    let start = [
        boxed(b"ftyp", b"isom\0\0\0\0"),
        boxed(b"mdat", b"seenSECRET"),
    ]
    .concat();
    let at = start.len() as u32 - 10;
    let mut mvhd = vec![0; 100];
    mvhd[14..20].copy_from_slice(&[2, 88, 0, 0, 5, 220]);
    let mut moov = boxed(b"mvhd", &mvhd);
    moov.extend(track(b"vide", (at, 4), b""));
    for kind in [b"meta", b"fdsc", b"text", b"tmcd", b"gps "] {
        moov.extend(track(kind, (at + 4, 6), b""));
    }
    moov.extend(boxed(b"udta", b"SECRET"));
    moov.extend(more);
    [start, boxed(b"moov", &moov)].concat()
}

/// A sound of each kind with notes wherever there may be some.
fn noted_sounds() -> Vec<(&'static str, Vec<u8>)> {
    let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
    frame.resize(417, 0);
    let frames = frame.repeat(20);
    let tag = [&b"TAGSECRET"[..], &[0; 119]].concat();
    let late = b"ID3\x04\0\x10\0\0\0\x06SECRET3DI\x04\0\x10\0\0\0\x06";
    let words = b"LYRICSBEGINSECRETLYRICSEND";
    let mut foot = b"APETAGEX\xD0\x07\0\0\x26\0\0\0\x01\0\0\0".to_vec();
    foot.resize(32, 0);
    let ape = [b"SECRET", &foot[..]].concat();
    let piece =
        |name: &[u8], long: u32, body: &[u8]| [name, &long.to_le_bytes()[..], body].concat();
    let wave = |long: u32| {
        let mut fmt = vec![1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0];
        fmt = piece(b"fmt ", 16, &fmt);
        let data = piece(b"data", long, &[7; 4000]);
        let list = piece(b"LIST", 14, b"INFOIARTSECRET");
        let id3 = piece(b"id3 ", 6, b"SECRET");
        [&b"RIFF\0\0\0\0WAVE"[..], &fmt, &data, &list, &id3].concat()
    };
    vec![
        (
            "front.mp3",
            [b"ID3\x03\0\0\0\0\0\x06SECRET", &frames[..]].concat(),
        ),
        ("line.mp3", [&frames[..], &tag, b"\n"].concat()),
        ("zeros.mp3", [&frames[..], &tag, &[0; 16]].concat()),
        ("late.mp3", [&frames[..], late, &tag].concat()),
        ("words.mp3", [&frames[..], words, &ape, &tag].concat()),
        ("whole.wav", wave(4000)),
        ("open.wav", wave(0)),
        ("open2.wav", wave(u32::MAX)),
    ]
}

fn holds_secret(pptx: &[u8]) -> Option<String> {
    let file = sound(pptx);
    let photo = to_base64(b"0Exif\0\0SECRET");
    file.parts()
        .find(|(_, p)| {
            let has = |w: &[u8]| p.data.windows(w.len()).any(|x| x == w);
            // Somewhere within base64 too, whatever stands before it.
            has(b"SECRET") || has(b"RXhpZ") || has(&photo.as_bytes()[4..12])
        })
        .map(|(name, _)| name.to_owned())
}

#[test]
fn files_do_not_say_who_made_them() {
    for (name, data) in noted() {
        let json = format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "background_picture": "{name}", "content": {{"type": "picture", "src": "{name}", "alt": "A"}}}}]}}"#
        );
        let mut assets = Assets::new();
        assets.insert(name.into(), data);
        let out = render(json.as_bytes(), &assets, &Limits::default())
            .unwrap_or_else(|f| panic!("{name}: {f}"));
        assert_eq!(holds_secret(&out.pptx), None, "{name}");
    }
    let mut all = noted_sounds();
    all.push(("a.mp4", film(b"")));
    for (name, data) in all {
        let kind = if name == "a.mp4" { "video" } else { "audio" };
        let json = format!(
            r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {{"type": "{kind}", "src": "{name}", "alt": "A"}}}}]}}"#
        );
        let mut assets = Assets::new();
        assert!(data.windows(6).any(|w| w == b"SECRET"));
        let sound_of_it = data.windows(4000).any(|w| w == [7; 4000]);
        assets.insert(name.into(), data);
        let out = render(json.as_bytes(), &assets, &Limits::default())
            .unwrap_or_else(|f| panic!("{name}: {f}"));
        assert_eq!(holds_secret(&out.pptx), None, "{name}");
        // What is seen and heard stays.
        let file = sound(&out.pptx);
        let has = |w: &[u8]| {
            file.parts()
                .any(|(_, p)| p.data.windows(w.len()).any(|x| x == w))
        };
        assert!(!sound_of_it || has(&[7; 4000]), "{name}");
        assert!(name != "a.mp4" || has(b"seen\0\0\0\0\0\0"));
    }
}

#[test]
fn pictures_of_a_template_do_not_say_who_made_them() {
    const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
    let plain = r#"{"kheru": 1, "slides": [{"title": "T"}]}"#;
    let out = render(plain.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let mut all = Vec::new();
    for (name, data) in noted() {
        let kind = match name {
            "a.jpg" => "image/jpeg",
            "a.png" => "image/png",
            "a.gif" => "image/gif",
            _ => "image/svg+xml",
        };
        all.push((name, kind, data.clone()));
        // What a part is counts, not what it is called.
        all.push((
            if name == "a.svg" { "b.png" } else { name },
            "image/png",
            data,
        ));
    }
    // A picture as Windows and scanners write it, and one of the web.
    let tiff = b"II*\0\x08\0\0\0\x02\0\x0F\x01\x02\0\x06\0\0\0\x26\0\0\0\x32\x01\x02\0\x06\0\0\0\x26\0\0\0\0\0\0\0SECRET";
    all.push(("a.tiff", "image/tiff", tiff.to_vec()));
    let webp = b"RIFF\x24\0\0\0WEBPVP8X\x0A\0\0\0\x0C\0\0\0\0\0\0\0\0\0EXIF\x06\0\0\0SECRET";
    all.push(("a.webp", "image/webp", webp.to_vec()));
    for (name, data) in noted_sounds() {
        let kind = if name.ends_with("wav") {
            "audio/wav"
        } else {
            "audio/mpeg"
        };
        all.push((name, kind, data));
    }
    all.push(("a.mp4", "video/mp4", film(b"")));
    all.push(("b.mp4", "application/octet-stream", film(b"")));
    all.push((
        "c.mp4",
        "video/mp4",
        [film(b""), b"\0\0\0\x40junk".to_vec()].concat(),
    ));
    for (name, kind, data) in all {
        let mut file = sound(&out.pptx);
        let part = format!("/ppt/media/{name}");
        file.put(&part, kind, data).unwrap();
        file.relate(MASTER, kheru_ooxml::ns::rel::IMAGE, &part);
        let mut assets = Assets::new();
        assets.insert("t.pptx".into(), file.write().unwrap());
        let json = r#"{"kheru": 1, "template": "t.pptx", "slides": [{"title": "T"}]}"#;
        let made = render(json.as_bytes(), &assets, &Limits::default())
            .unwrap_or_else(|f| panic!("{name}: {f}"));
        assert!(sound(&made.pptx).contains(&part), "{name}");
        assert_eq!(holds_secret(&made.pptx), None, "{name}");
        // A file that is changed keeps what is its own.
        let json = r#"{"kheru": 1, "edit": "t.pptx", "changes": [{"slide": 1, "title": "N"}]}"#;
        let made = render(json.as_bytes(), &assets, &Limits::default()).unwrap();
        assert!(holds_secret(&made.pptx).is_some(), "{name}");
    }
}

/// A template, and a file that is changed, with this part among its media.
fn with_media(kind: &str, data: Vec<u8>) -> [Result<kheru::Output, kheru::Failure>; 2] {
    let plain = r#"{"kheru": 1, "slides": [{"title": "T"}]}"#;
    let out = render(plain.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    let mut file = sound(&out.pptx);
    file.put("/ppt/media/a.bin", kind, data).unwrap();
    let master = "/ppt/slideMasters/slideMaster1.xml";
    let media = "http://schemas.microsoft.com/office/2007/relationships/media";
    file.relate(master, media, "/ppt/media/a.bin");
    let mut assets = Assets::new();
    assets.insert("t.pptx".into(), file.write().unwrap());
    [
        r#"{"kheru": 1, "template": "t.pptx", "slides": [{"title": "T"}]}"#,
        r#"{"kheru": 1, "edit": "t.pptx", "changes": [{"slide": 1, "title": "N"}]}"#,
    ]
    .map(|json| render(json.as_bytes(), &assets, &Limits::default()))
}

#[test]
fn films_of_a_template_lead_nowhere() {
    let away = film(&track(b"vide", (0, 0), b"http://evil.example/x.mp4"));
    let packed = boxed(b"moov", &boxed(b"cmov", b"zz"));
    let list = br#"<asx version="3.0"><entry><ref href="http://evil.example/x"/></entry></asx>"#;
    for (kind, data) in [
        ("video/mp4", away.clone()),
        ("application/octet-stream", away.clone()),
        ("image/png", away),
        ("video/quicktime", packed),
        ("video/x-ms-asf", list.to_vec()),
        (
            "audio/x-mpegurl",
            b"#EXTM3U\nhttp://evil.example/x".to_vec(),
        ),
    ] {
        for made in with_media(kind, data.clone()) {
            let problems = made.err().unwrap_or_else(|| panic!("{kind}")).problems;
            assert!(problems[0].message.contains("a.bin"), "{problems:?}");
        }
    }
    for list in [
        &b"# my list\nhttp://evil.example/a.mp3"[..],
        b"http://evil.example/a.mp3",
        b"RTSPtext\r\nrtsp://evil.example/a",
        b"\xFF\xFE#\0E\0X\0T\0",
        // Signs that no text holds do not make a sound of it.
        b"#EXTM3U\n#\x01\nhttp://evil.example/a.mp3",
        b"[playlist]\n;\x02\nFile1=http://evil.example/a",
        b"<ASX version=\"3.0\"><!--\x01--><Ref/></ASX>",
        &[
            b"#EXTM3U\n#",
            "\u{e9}".repeat(300).as_bytes(),
            b"\nhttp://evil.example/a",
        ]
        .concat(),
        b"\xFF\xFE#\0E\0X\0T\0M\x003\0U\0\x22\x6F",
        b"\xFE\xFF\0<\0a\0s\0x\0>\x6F\x22",
        b"\0\x01h\0t\0t\0p\0:\0/\0/\0e\0",
    ] {
        for kind in ["audio/x-mpegurl", "video/mp4"] {
            for made in with_media(kind, list.to_vec()) {
                let problems = made.err().unwrap_or_else(|| panic!("{kind}")).problems;
                assert!(problems[0].message.contains("addresses"), "{problems:?}");
            }
        }
    }
    for made in with_media(
        "text/vtt",
        b"<tt xmlns=\"http://www.w3.org/ns/ttml\"/>".to_vec(),
    ) {
        let problems = made.err().unwrap().problems;
        assert!(problems[0].message.contains("subtitles"), "{problems:?}");
    }
    // Who wrote subtitles is not told on; a file that is changed keeps it.
    let vtt = b"WEBVTT\n\nNOTE SECRET\n\n00:01.000 --> 00:02.000\nx".to_vec();
    let [made, changed] = with_media("text/vtt", vtt);
    assert_eq!(holds_secret(&made.unwrap().pptx), None);
    assert!(holds_secret(&changed.unwrap().pptx).is_some());
    let [made, _] = with_media("text/vtt", b"WEBVTT\n\nSECRET".to_vec());
    let told = made.unwrap().warnings;
    assert!(
        told.iter().any(|w| w.message.contains("subtitles")),
        "{told:?}"
    );
    // What cannot be cleaned is told.
    let [made, _] = with_media(
        "video/x-ms-wmv",
        b"\x30\x26\xB2\x75\x8E\x66\xCF\x11 a film".to_vec(),
    );
    let told = made.unwrap().warnings;
    assert!(told.iter().any(|w| w.message.contains("WMV")), "{told:?}");
}

#[test]
fn a_tiff_of_a_template_with_more_pages_than_are_gone_through_is_told_of() {
    // Pages one behind the other, each with a note.
    let pages = |many: u32| {
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        for page in 1..=many {
            out.extend(b"\x01\0\x0F\x01\x02\0\x04\0\0\0who\0");
            let next = if page < many { out.len() as u32 + 4 } else { 0 };
            out.extend(next.to_le_bytes());
        }
        out
    };
    let told = |many: u32| {
        let [made, _] = with_media("image/tiff", pages(many));
        let told = made.unwrap().warnings;
        told.iter().any(|w| w.message.contains("TIFF"))
    };
    assert!(!told(3) && told(1001));
}

#[test]
fn films_are_cleaned_in_time_and_without_much_stack() {
    let deep: Vec<u8> = (0..100_000u32)
        .flat_map(|i| [(8 * (100_000 - i)).to_be_bytes(), *b"trak"].concat())
        .collect();
    let many: Vec<u8> = (0..10_000)
        .flat_map(|_| track(b"meta", (8, 8_000_000), b""))
        .collect();
    let mut long = film(&many);
    long.extend(boxed(b"mdat", &vec![1; 10_000_000]));
    let words = [&[0xFF, 0xFB, 0x90, 0][..], &[0; 413]].concat().repeat(20);
    let words = [words, b"LYRICSEND".repeat(1_000_000)].concat();
    let begun = std::time::Instant::now();
    with_small_stack(move || {
        for (kind, data) in [
            ("video/mp4", film(&deep)),
            ("video/mp4", long),
            ("audio/mpeg", words),
        ] {
            let [made, _] = with_media(kind, data);
            made.unwrap_or_else(|f| panic!("{kind}: {f}"));
        }
    });
    assert!(begun.elapsed().as_secs() < 30, "{:?}", begun.elapsed());
}

/// Runs something with as much stack as a thread has that says nothing.
fn with_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn nesting_does_not_use_up_the_stack() {
    let nested = |open: &str, inner: &str, close: &str, n: usize| {
        format!("{}{inner}{}", open.repeat(n), close.repeat(n))
    };
    for n in [4, 14, 20, 31, 60, 120, 5000] {
        let group = nested(
            r#"{"type": "group", "elements": ["#,
            r#"{"type": "shape", "content": "x"}"#,
            "]}",
            n,
        );
        let list = nested(r#"["x", "#, r#""y""#, "]", n);
        let tex = nested(r"\\sqrt{\\frac{1}{", "x", "}}", n);
        let open: String = (0..n).map(|i| format!("subgraph s{i}\\n")).collect();
        let mermaid = format!("{open}x-->y\\n{}", "end\\n".repeat(n));
        let call = nested("(", "1", ")", n);
        for json in [
            format!(r#"{{"kheru": 1, "slides": [{{"title": "T", "elements": [{group}]}}]}}"#),
            format!(r#"{{"kheru": 1, "slides": [{{"title": "T", "bullets": {list}}}]}}"#),
            format!(r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {list}}}]}}"#),
            format!(r#"{{"kheru": 1, "slides": [{{"title": "T", "equation": "{tex}"}}]}}"#),
            format!(
                r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {{"type": "diagram", "source": "flowchart TD\n{mermaid}"}}}}]}}"#
            ),
            format!(r#"{{"kheru": 1, "slides": [{{"title": "{{{{{call}}}}}"}}]}}"#),
        ] {
            with_small_stack(move || {
                let data = serde_json::json!({"a": 1});
                let done = kheru::render_with_data(
                    json.as_bytes(),
                    Some(&data),
                    &Assets::new(),
                    &Limits::default(),
                );
                // What is nested a little is drawn, so the rest is not
                // refused for another reason.
                if n == 4 {
                    done.unwrap_or_else(|f| panic!("{json}: {f}"));
                }
            });
        }
    }
}

#[test]
fn nesting_in_files_does_not_use_up_the_stack() {
    const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
    let plain = r#"{"kheru": 1, "slides": [{"title": "T"}]}"#;
    let out = render(plain.as_bytes(), &Assets::new(), &Limits::default()).unwrap();
    for n in [4, 124, 250, 20_000] {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><filter id="f"><feOffset/></filter><clipPath id="c"><rect width="5" height="5"/></clipPath>{}<rect width="9" height="9"/>{}</svg>"##,
            r##"<g opacity=".9" clip-path="url(#c)" filter="url(#f)">"##.repeat(n),
            "</g>".repeat(n)
        );
        let mut assets = Assets::new();
        assets.insert("a.svg".into(), svg.into_bytes());
        let mut file = sound(&out.pptx);
        let master = text(&file, MASTER);
        let kind = file.get(MASTER).unwrap().content_type.clone();
        let deep = format!(
            "{}{}</p:spTree>",
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="90" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#.repeat(n),
            "</p:grpSp>".repeat(n)
        );
        file.put_xml(MASTER, &kind, master.replace("</p:spTree>", &deep))
            .unwrap();
        assets.insert("t.pptx".into(), file.write().unwrap());
        with_small_stack(move || {
            for json in [
                r#"{"kheru": 1, "slides": [{"title": "T", "content": {"type": "picture", "src": "a.svg", "alt": "A"}}]}"#,
                r#"{"kheru": 1, "template": "t.pptx", "slides": [{"title": "T"}]}"#,
            ] {
                let done = render(json.as_bytes(), &assets, &Limits::default());
                if n == 4 {
                    done.unwrap_or_else(|f| panic!("{json}: {f}"));
                }
            }
            let _ = kheru_view::draw(
                &assets["t.pptx"],
                &kheru_view::Options::default(),
                &kheru_view::Limits::default(),
            );
        });
    }
}

#[test]
fn small_files_that_claim_to_be_large_cost_nothing() {
    let mut png = solid_png(4, 4, [1, 2, 3, 255]);
    png[16..24].copy_from_slice(&[0x7F, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF, 0xFF]);
    let mut open = solid_png(4, 4, [1, 2, 3, 255]);
    open[33..37].copy_from_slice(&[0xFF; 4]);
    let gif = b"GIF89a\xFF\xFF\xFF\xFF\xF7\0\0".to_vec();
    let jpeg = vec![
        0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0xFF, 0xFF, 0xFF, 0xFF, 1, 1, 0x11, 0,
    ];
    let film = b"\0\0\0\x10ftypisom\0\0\0\0\0\0\0\x01moov\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xF0".to_vec();
    let wave = b"RIFF\xFF\xFF\xFF\xFFWAVEfmt \xFF\xFF\xFF\xFF".to_vec();
    let mp3 = b"ID3\x03\0\0\x7F\x7F\x7F\x7F\xFF\xFB\x90\0".to_vec();
    let zip = b"PK\x05\x06\0\0\0\0\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\0\0".to_vec();
    let start = Instant::now();
    for (what, data, refused) in [
        ("picture", png, true),
        // Its size is sound; only its pixels break off.
        ("picture", open, false),
        ("picture", gif, true),
        ("picture", jpeg, true),
        ("video", film, true),
        ("audio", wave, true),
        ("audio", mp3, true),
        ("template", zip, true),
    ] {
        let mut assets = Assets::new();
        assets.insert("a".into(), data);
        let json = if what == "template" {
            r#"{"kheru": 1, "template": "a", "slides": [{"title": "T"}]}"#.to_owned()
        } else {
            format!(
                r#"{{"kheru": 1, "slides": [{{"title": "T", "content": {{"type": "{what}", "src": "a", "alt": "A"}}}}]}}"#
            )
        };
        let done = check(json.as_bytes(), &assets, &Limits::default());
        assert_eq!(done.is_err(), refused, "{json}: {done:?}");
    }
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn text_in_the_workbook_of_a_chart_is_no_formula() {
    let json = r#"{"kheru": 1, "slides": [{"title": "T", "content": {"type": "chart", "kind": "column",
        "categories": ["=HYPERLINK(\"http://x\")", "+1", "@SUM(1)"],
        "series": [{"name": "=1+1", "values": [1, 2, 3]}]}}]}"#;
    let out = render(json.as_bytes(), &Assets::new(), &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let file = sound(&out.pptx);
    let (_, book) = file
        .parts()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .unwrap();
    let book = kheru_ooxml::opc::Package::read(&book.data, &kheru_ooxml::Limits::default());
    let book = book.unwrap();
    let mut found = false;
    for (name, part) in book.parts().filter(|(n, _)| n.contains("/worksheets/")) {
        let sheet = String::from_utf8_lossy(&part.data);
        assert!(!sheet.contains("<f"), "{name}: {sheet}");
        found = true;
    }
    assert!(found);
}

#[test]
fn the_same_input_gives_the_same_file() {
    let example = include_bytes!("../../../examples/plant.svg");
    let mut assets = Assets::new();
    assets.insert("a.svg".into(), example.to_vec());
    let json = r#"{"kheru": 1, "slides": [{"title": "T", "notes": "N", "content": {"type": "picture", "src": "a.svg", "alt": "A"}},
        {"title": "D", "diagram": "flowchart LR\n a --> b"},
        {"title": "C", "content": {"type": "chart", "kind": "column", "categories": ["a"], "series": [{"name": "s", "values": [1]}]}}]}"#;
    let once = render(json.as_bytes(), &assets, &Limits::default()).unwrap();
    let again = render(json.as_bytes(), &assets, &Limits::default()).unwrap();
    assert!(once.pptx == again.pptx);
}
