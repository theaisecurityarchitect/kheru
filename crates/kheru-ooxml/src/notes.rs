//! What cameras and programs note in photos and films besides what is seen
//! and heard: where and when they were taken, with what, by whom, and small
//! previews that may still show what was cut away. It is taken out before a
//! file is passed on.

use crate::error::Limits;
use crate::xml::{self, Element, Node};
use crate::{clip, image, svg};

/// The picture without such notes. What is seen stays byte for byte as it
/// is, and so do the colour profile and the resolution. A file of another
/// kind stays as it is; for an SVG there is [`plain_svg`]. Of one that
/// breaks off, what can be read stays.
pub fn plain_picture(data: Vec<u8>) -> Vec<u8> {
    let plain = if data.starts_with(&[0xFF, 0xD8]) {
        jpeg(&data)
    } else if data.starts_with(PNG) {
        png(&data)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        gif(&data)
    } else {
        return data;
    };
    // The same file again, if there was nothing to take out.
    if plain.len() == data.len() {
        data
    } else {
        plain
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn jpeg(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    out.extend(&data[..2]);
    let mut at = 2usize;
    loop {
        // What stands between two parts is passed over by every reader.
        let Some(step) = data[at..].iter().position(|b| *b == 0xFF) else {
            return out;
        };
        at += step;
        while data.get(at + 1) == Some(&0xFF) {
            at += 1;
        }
        let Some(&marker) = data.get(at + 1) else {
            return out;
        };
        match marker {
            // The end: what follows is a preview or a short film.
            0xD9 => {
                out.extend([0xFF, 0xD9]);
                return out;
            }
            0x01 | 0xD0..=0xD7 => {
                out.extend([0xFF, marker]);
                at += 2;
                continue;
            }
            0 => {
                at += 2;
                continue;
            }
            _ => {}
        }
        let Some(long) = data.get(at + 2..at + 4) else {
            return out;
        };
        let end = at + 2 + usize::from(u16::from_be_bytes([long[0], long[1]]));
        let Some(body) = data.get(at + 4..end) else {
            return out;
        };
        match marker {
            // Behind the resolution there may be a small picture.
            0xE0 if body.starts_with(b"JFIF\0") && body.len() >= 14 => {
                out.extend([0xFF, 0xE0, 0, 16]);
                out.extend(&body[..12]);
                out.extend([0, 0]);
            }
            // Colours are read by these.
            0xE2 if body.starts_with(b"ICC_PROFILE\0") => out.extend(&data[at..end]),
            0xEE if body.starts_with(b"Adobe") => {
                let body = &body[..body.len().min(12)];
                out.extend([0xFF, 0xEE, 0, body.len() as u8 + 2]);
                out.extend(body);
            }
            // Tables, sizes and pixels.
            0xC0..=0xCF | 0xDA..=0xDF => out.extend(&data[at..end]),
            _ => {}
        }
        at = end;
        if marker == 0xDA {
            // The pixels go on to the next mark that is none of theirs.
            let mut next = at;
            loop {
                let Some(step) = data[next..].iter().position(|b| *b == 0xFF) else {
                    // Cut off: what there is stays.
                    out.extend(&data[at..]);
                    return out;
                };
                next += step;
                match data.get(next + 1) {
                    Some(0 | 0xD0..=0xD7) => next += 2,
                    Some(0xFF) => next += 1,
                    Some(_) => break,
                    None => {
                        out.extend(&data[at..]);
                        return out;
                    }
                }
            }
            out.extend(&data[at..next]);
            at = next;
        }
    }
}

fn png(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    out.extend(PNG);
    let mut at = PNG.len();
    loop {
        let Some(head) = data.get(at..at + 8) else {
            return out;
        };
        let long = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = &head[4..];
        // Of what need not be understood, only what changes how the pixels
        // look stays.
        let stays = matches!(
            kind,
            b"IHDR"
                | b"PLTE"
                | b"IDAT"
                | b"IEND"
                | b"tRNS"
                | b"gAMA"
                | b"cHRM"
                | b"sRGB"
                | b"iCCP"
                | b"cICP"
                | b"sBIT"
                | b"bKGD"
                | b"pHYs"
                | b"acTL"
                | b"fcTL"
                | b"fdAT"
        );
        let part = at
            .checked_add(12)
            .and_then(|e| e.checked_add(long))
            .and_then(|end| data.get(at..end));
        let Some(part) = part else {
            // Cut off: the pixels there are stay.
            if kind == b"IDAT" {
                out.extend(&data[at..]);
            }
            return out;
        };
        if stays {
            out.extend(part);
        }
        if kind == b"IEND" {
            return out;
        }
        at += part.len();
    }
}

fn gif(data: &[u8]) -> Vec<u8> {
    let colours = |flags: u8| match flags & 0x80 {
        0 => 0,
        _ => 3usize << ((flags & 7) + 1),
    };
    // The end of a row of blocks, each of which says how long it is.
    let blocks = |mut at: usize| loop {
        match data.get(at) {
            Some(0) => return Some(at + 1),
            Some(n) => at += 1 + usize::from(*n),
            None => return None,
        }
    };
    let Some(start) = data
        .get(10)
        .map(|f| 13 + colours(*f))
        .filter(|s| *s <= data.len())
    else {
        return data.to_vec();
    };
    let mut out = Vec::with_capacity(data.len());
    out.extend(&data[..start]);
    let mut at = start;
    loop {
        let (body, stays) = match data.get(at) {
            Some(0x21) => {
                let name = data.get(at + 3..at + 14).unwrap_or_default();
                let stays = match data.get(at + 1) {
                    Some(0xF9) => true,
                    // How often a moving picture is played.
                    Some(0xFF) => matches!(name, b"NETSCAPE2.0" | b"ANIMEXTS1.0"),
                    _ => false,
                };
                (at + 2, stays)
            }
            Some(0x2C) => match data.get(at + 9) {
                Some(flags) => (at + 11 + colours(*flags), true),
                None => return out,
            },
            Some(0x3B) => {
                out.push(0x3B);
                return out;
            }
            _ => return out,
        };
        let end = blocks(body);
        if stays {
            out.extend(data.get(at..end.unwrap_or(data.len())).unwrap_or_default());
        }
        let Some(end) = end else {
            return out;
        };
        at = end;
    }
}

/// The SVG without what drawing programs note in it: comments, details about
/// the file and its author, names and places of files, titles and
/// descriptions nobody sees, and the notes of the photos it carries. One
/// that has none of it stays byte for byte as it is, and so does one that
/// cannot be read.
pub fn plain_svg(data: Vec<u8>, limits: &Limits) -> Vec<u8> {
    let has = |word: &[u8]| data.windows(word.len()).any(|w| w == word);
    // These are gone once the file is read.
    let mut changed = has(b"<!--") || has(b"<?xpacket");
    let limits = Limits {
        max_xml_depth: limits.max_xml_depth.min(128),
        ..limits.clone()
    };
    let Ok(mut root) = xml::parse(&data, &limits) else {
        return data;
    };
    // Without rules that ask for them, attributes for programs do nothing.
    let mut asked = false;
    root.walk(&mut |e| asked |= e.local() == "style" && e.text().contains('['));
    let mut todo = vec![(&mut root, String::new())];
    while let Some((e, around)) = todo.pop() {
        let drawing = &*e.ns == svg::SVG_NS;
        if !drawing || matches!(e.local(), "metadata" | "title" | "desc") {
            // Its place is kept: rules may count what stands around it.
            if !drawing || !e.children.is_empty() || !e.attrs.is_empty() {
                *e = Element::new(&format!("{around}metadata"), svg::SVG_NS);
                changed = true;
            }
            continue;
        }
        let before = e.attrs.len();
        e.attrs.retain(|a| {
            let note = if let Some(ns) = &a.ns {
                svg::is_note_namespace(ns)
            } else if a.name.starts_with("xmlns:") {
                svg::is_note_namespace(&a.value)
            } else {
                !asked && a.name.starts_with("data-")
            };
            !note
        });
        changed |= e.attrs.len() != before;
        for a in &mut e.attrs {
            let plain = if a.name.rsplit(':').next() == Some("href") {
                plain_address(&a.value)
            } else if a.name == "style" {
                Some(svg::without_comments(&a.value)).filter(|t| *t != a.value)
            } else {
                None
            };
            if let Some(plain) = plain {
                a.value = plain;
                changed = true;
            }
        }
        if e.local() == "style" {
            let sheet = e.text();
            let plain = svg::without_comments(&sheet);
            if plain != sheet {
                e.children = vec![Node::Text(plain)];
                changed = true;
            }
        }
        // How names of SVG begin here.
        let prefix = e.name[..e.name.len() - e.local().len()].to_owned();
        todo.extend(e.elements_mut().map(|child| (child, prefix.clone())));
    }
    if changed {
        root.to_document().into_bytes()
    } else {
        data
    }
}

/// The picture within an address without its notes, if it has any.
fn plain_address(address: &str) -> Option<String> {
    let (head, body) = address.split_once(',')?;
    if !head
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("data:image/")
    {
        return None;
    }
    let data = image::base64(body)?;
    let plain = plain_picture(data.clone());
    (plain != data).then(|| format!("{head},{}", image::to_base64(&plain)))
}

/// The sound without what is said about the piece and who recorded it, in an
/// MP3 or WAV file. Another file stays as it is; for films and sounds in
/// boxes there is [`clear_film`].
pub fn plain_sound(data: Vec<u8>) -> Vec<u8> {
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
        return wave(&data);
    }
    let start = clip::tags(&data).min(data.len());
    let is_mp3 = start > 0 || data.first() == Some(&0xFF);
    if !is_mp3 {
        return data;
    }
    // The notes at the end stand one behind the other.
    let mut end = data.len();
    loop {
        let sound = &data[start..end];
        let long = if sound.len() >= 128 && sound[sound.len() - 128..].starts_with(b"TAG") {
            128
        } else if sound.len() >= 32 && sound[sound.len() - 32..].starts_with(b"APETAGEX") {
            let foot = &sound[sound.len() - 32..];
            let long = u32::from_le_bytes([foot[12], foot[13], foot[14], foot[15]]) as usize;
            let head = if foot[23] & 0x80 == 0 { 0 } else { 32 };
            long.max(32).saturating_add(head)
        } else if sound.ends_with(b"LYRICS200") && sound.len() >= 15 {
            let digits = &sound[sound.len() - 15..sound.len() - 9];
            let long = std::str::from_utf8(digits)
                .ok()
                .and_then(|d| d.parse().ok());
            long.unwrap_or(0usize).saturating_add(15)
        } else if sound.ends_with(b"LYRICSEND") {
            // At most 5100 characters stand between the two words.
            let from = sound.len().saturating_sub(5200);
            match sound[from..].windows(11).position(|w| w == b"LYRICSBEGIN") {
                Some(at) => sound.len() - from - at,
                None => 9,
            }
        } else if sound.len() >= 227 && sound[sound.len() - 227..].starts_with(b"TAG+") {
            227
        } else {
            break;
        };
        end = end.saturating_sub(long).max(start);
    }
    if (start, end) == (0, data.len()) {
        data
    } else {
        data[start..end].to_vec()
    }
}

fn wave(data: &[u8]) -> Vec<u8> {
    let mut out = data[..12].to_vec();
    let mut at = 12usize;
    while let Some(head) = data.get(at..at + 8) {
        let long = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let sound = &head[..4] == b"data";
        // A recorder that was stopped may have left the length open.
        let end = match at.checked_add(8).and_then(|b| b.checked_add(long)) {
            Some(end) if end <= data.len() && !(sound && long == 0) => end,
            _ => data.len(),
        };
        if sound || matches!(&head[..4], b"fmt " | b"fact") {
            out.extend(&data[at..end]);
            if (end - at) % 2 == 1 {
                out.push(0);
            }
        }
        at = end + (end - at) % 2;
        if sound {
            break;
        }
    }
    if out.len() >= data.len() {
        return data.to_vec();
    }
    let long = (out.len() as u32 - 8).to_le_bytes();
    out[4..8].copy_from_slice(&long);
    out
}

/// Takes the notes out of a film or sound in an MP4 or QuickTime file. The
/// places they had become free space, so that nothing moves.
pub fn clear_film(data: &mut [u8]) {
    // The kinds of boxes that hold others, and how deep they are looked at.
    let mut todo = vec![(0, data.len(), true)];
    let mut left = 10_000usize;
    while let Some((mut at, end, top)) = todo.pop() {
        while let Some(head) = data.get(at..).filter(|_| at < end).and_then(|d| d.get(..8)) {
            if left == 0 {
                return;
            }
            left -= 1;
            let kind: [u8; 4] = [head[4], head[5], head[6], head[7]];
            let (start, long) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
                0 => (8, end - at),
                1 => {
                    let Some(long) = data.get(at + 8..at + 16).and_then(|l| l.try_into().ok())
                    else {
                        break;
                    };
                    let long = u64::from_be_bytes(long);
                    (16, usize::try_from(long).unwrap_or(usize::MAX))
                }
                n => (8, n as usize),
            };
            let Some(next) = at.checked_add(long).filter(|n| long >= start && *n <= end) else {
                break;
            };
            match &kind {
                b"udta" | b"meta" | b"uuid" => {
                    data[at + 4..at + 8].copy_from_slice(b"free");
                    data[at + start..next].fill(0);
                }
                b"moov" if top => todo.push((at + start, next, false)),
                b"trak" if !top => todo.push((at + start, next, false)),
                _ => {}
            }
            at = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(marker: u8, body: &[u8]) -> Vec<u8> {
        let long = (body.len() as u16 + 2).to_be_bytes();
        [&[0xFF, marker], &long[..], body].concat()
    }

    #[test]
    fn notes_of_a_camera_are_taken_out_of_a_jpeg() {
        let scan = [part(0xDA, &[1, 2, 3]), vec![9, 0xFF, 0, 8, 0xFF, 0xD0, 7]].concat();
        let seen = [
            vec![0xFF, 0xD8],
            part(0xE0, b"JFIF\0\x01\x01\0\0\x48\0\x48\0\0"),
            part(0xE2, b"ICC_PROFILE\0colours"),
            part(0xDB, b"table"),
            scan.clone(),
            part(0xC4, b"codes"),
            scan.clone(),
            vec![0xFF, 0xD9],
        ];
        let noted = [
            seen[0].clone(),
            part(0xE1, b"Exif\0\0where"),
            // With a small picture behind the resolution.
            part(0xE0, b"JFIF\0\x01\x01\0\0\x48\0\x48\x01\x01rgb"),
            b"between".to_vec(),
            part(0xF0, b"of no known kind"),
            part(0xE2, b"MPF\0previews"),
            seen[2].clone(),
            part(0xED, b"Photoshop 3.0\0who"),
            seen[3].clone(),
            part(0xFE, b"a comment"),
            seen[4].clone(),
            seen[5].clone(),
            seen[6].clone(),
            seen[7].clone(),
            b"a short film".to_vec(),
        ]
        .concat();
        assert_eq!(plain_picture(noted.clone()), seen.concat());
        assert_eq!(plain_picture(seen.concat()), seen.concat());
        // What is cut off or damaged does no harm.
        for at in 0..noted.len() {
            plain_picture(noted[..at].to_vec());
            let mut other = noted.clone();
            other[at] ^= 0x5A;
            plain_picture(other);
        }
    }

    #[test]
    fn notes_are_taken_out_of_a_png() {
        let chunk = |kind: &[u8], body: &[u8]| {
            let long = (body.len() as u32).to_be_bytes();
            [&long[..], kind, body, &[1, 2, 3, 4]].concat()
        };
        let start = b"\x89PNG\r\n\x1a\n".to_vec();
        let (head, shown) = (chunk(b"IHDR", b"size"), chunk(b"pHYs", b"points"));
        let (pixels, end) = (chunk(b"IDAT", b"pixels"), chunk(b"IEND", b""));
        let noted = [
            start.clone(),
            head.clone(),
            chunk(b"eXIf", b"where"),
            shown.clone(),
            chunk(b"iTXt", b"who"),
            pixels.clone(),
            chunk(b"tIME", b"when"),
            end.clone(),
            b"more".to_vec(),
        ]
        .concat();
        let plain = [start, head, shown, pixels, end].concat();
        assert_eq!(plain_picture(noted.clone()), plain);
        for at in 0..noted.len() {
            plain_picture(noted[..at].to_vec());
        }
    }

    fn has(data: &[u8], word: &str) -> bool {
        data.windows(word.len()).any(|w| w == word.as_bytes())
    }

    #[test]
    fn notes_do_not_stay_in_a_file_that_breaks_off() {
        let png = image::solid_png(4, 4, [1, 2, 3, 255]);
        let note = b"\0\0\0\x05tEXtwhereCRC!";
        let noted = [&png[..33], &note[..], &png[33..png.len() - 16]].concat();
        assert!(has(&noted, "where") && !has(&plain_picture(noted), "where"));
        let jpeg = [&[0xFF, 0xD8][..], &part(0xE1, b"where"), &[0xFF, 0xC0, 9]].concat();
        assert!(!has(&plain_picture(jpeg), "where"));
    }

    #[test]
    fn notes_are_taken_out_of_a_gif() {
        let head = b"GIF89a\x01\0\x01\0\x80\0\0abcdef".to_vec();
        let again = b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0".to_vec();
        let time = b"\x21\xF9\x04\0\x0A\0\0\0".to_vec();
        let dots = b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0".to_vec();
        let plain = [
            head.clone(),
            again.clone(),
            time.clone(),
            dots.clone(),
            vec![0x3B],
        ]
        .concat();
        let noted = [
            head,
            b"\x21\xFE\x05where\x03who\0".to_vec(),
            again,
            b"\x21\xFF\x0BXMP DataXMP\x04when\0".to_vec(),
            time,
            dots,
            b"\x3Bmore".to_vec(),
        ]
        .concat();
        assert_eq!(plain_picture(noted.clone()), plain);
        assert_eq!(plain_picture(plain.clone()), plain);
        for at in 0..noted.len() {
            plain_picture(noted[..at].to_vec());
            let mut other = noted.clone();
            other[at] ^= 0xFF;
            plain_picture(other);
        }
    }

    #[test]
    fn notes_are_taken_out_of_an_svg() {
        let limits = Limits::default();
        let photo = [
            &[0xFF, 0xD8][..],
            &part(0xE1, b"Exif\0\0SECRET"),
            &part(0xC0, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]),
            &[0xFF, 0xD9],
        ]
        .concat();
        // With a prefix for SVG and without one.
        for p in ["", "s:"] {
            let own = p.trim_end_matches(':');
            let colon = if own.is_empty() { "" } else { ":" };
            let noted = format!(
                r##"<?xml version="1.0"?><!-- SECRET --><{p}svg xmlns{colon}{own}="http://www.w3.org/2000/svg"
 xmlns:i="http://www.inkscape.org/namespaces/inkscape" xmlns:d="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
 xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 9 9" i:export-filename="/Users/SECRET/a.png"><{p}title>SECRET</{p}title>
<d:namedview><i:page i:label="SECRET"/></d:namedview><{p}metadata>SECRET</{p}metadata><{p}style>/* SECRET */ .a {{ fill: red }}</{p}style>
<{p}g data-name="SECRET" id="g" style="/* SECRET */fill: blue"><{p}desc>SECRET</{p}desc><{p}text xml:space="preserve"> a &lt; b </{p}text></{p}g>
<{p}image width="1" height="1" xlink:href="data:image/jpeg;base64,{}"/></{p}svg><!-- SECRET -->"##,
                image::to_base64(&photo)
            );
            svg::check(noted.as_bytes(), 1000, &limits).unwrap();
            let plain = plain_svg(noted.clone().into_bytes(), &limits);
            let text = std::str::from_utf8(&plain).unwrap();
            svg::check(&plain, 1000, &limits).unwrap_or_else(|e| panic!("{e}: {text}"));
            assert!(
                !text.contains("SECRET") && !text.contains("inkscape"),
                "{text}"
            );
            let at = text.find("base64,").unwrap() + 7;
            let inner = image::base64(&text[at..at + text[at..].find('"').unwrap()]).unwrap();
            assert!(has(&photo, "SECRET") && !has(&inner, "SECRET"));
            for kept in [
                ".a { fill: red }",
                "> a &lt; b <",
                r#"id="g""#,
                r#"viewBox="0 0 9 9""#,
                "fill: blue",
            ] {
                assert!(text.contains(kept), "{kept}: {text}");
            }
            // Once is enough, and what has no notes stays as it is.
            assert_eq!(plain_svg(plain.clone(), &limits), plain);
        }
        let asked = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><style>[data-k] { fill: red }</style><g data-k="1"/></svg>"#;
        assert_eq!(plain_svg(asked.to_vec(), &limits), asked);
    }

    #[test]
    fn what_is_said_about_a_piece_is_taken_out_of_a_sound() {
        let sound = [&[0xFF, 0xFB, 0x90, 0][..], &[7; 413]].concat().repeat(3);
        let front = b"ID3\x03\0\0\0\0\0\x06SECRET".to_vec();
        let mut ape = b"SECRETAPETAGEX".to_vec();
        ape.extend(2000u32.to_le_bytes());
        ape.extend(38u32.to_le_bytes());
        ape.extend([0; 16]);
        let mut old = b"TAGSECRET".to_vec();
        old.resize(128, 0);
        let lyrics = b"LYRICSBEGINSECRET000017LYRICS200".to_vec();
        let noted = [front, sound.clone(), ape, lyrics, old].concat();
        assert!(plain_sound(noted.clone()) == sound);
        assert!(plain_sound(sound.clone()) == sound);
        for at in (0..noted.len()).step_by(7) {
            plain_sound(noted[..at].to_vec());
        }

        let piece = |name: &[u8], body: &[u8]| {
            let mut out = [name, &(body.len() as u32).to_le_bytes(), body].concat();
            out.resize(out.len().next_multiple_of(2), 0);
            out
        };
        let file = |pieces: &[Vec<u8>]| {
            let body = [b"WAVE".to_vec(), pieces.concat()].concat();
            [&b"RIFF"[..], &(body.len() as u32).to_le_bytes(), &body].concat()
        };
        let (form, dots) = (piece(b"fmt ", &[1; 16]), piece(b"data", b"sound"));
        let noted = file(&[
            piece(b"bext", b"SECRET"),
            form.clone(),
            piece(b"LIST", b"INFOIARTSECRETS"),
            dots.clone(),
            piece(b"id3 ", b"SECRET"),
        ]);
        assert_eq!(plain_sound(noted.clone()), file(&[form, dots]));
        for at in 0..noted.len() {
            plain_sound(noted[..at].to_vec());
        }
    }

    #[test]
    fn notes_of_a_film_become_free_space() {
        let boxed = |kind: &[u8], body: &[u8]| {
            [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
        };
        let track = boxed(
            b"trak",
            &[boxed(b"tkhd", b"t"), boxed(b"udta", b"name")].concat(),
        );
        let moov = [
            boxed(b"mvhd", b"m"),
            track,
            boxed(b"udta", &boxed(b"\xA9xyz", b"+48.1+011.5/")),
            boxed(b"meta", b"location"),
        ]
        .concat();
        let film = [
            boxed(b"ftyp", b"qt  "),
            boxed(b"mdat", b"udta and meta are only words here"),
            boxed(b"moov", &moov),
            boxed(b"uuid", b"more"),
        ]
        .concat();
        let mut plain = film.clone();
        clear_film(&mut plain);
        assert_eq!(plain.len(), film.len());
        let has = |d: &[u8], w: &[u8]| d.windows(w.len()).any(|x| x == w);
        for gone in [&b"+48.1"[..], b"location", b"name", b"more"] {
            assert!(has(&film, gone) && !has(&plain, gone));
        }
        assert!(has(&plain, b"udta and meta are only words here"));
        assert!(has(&plain, b"tkhd") && has(&plain, b"mvhd"));
        for at in 0..film.len() {
            clear_film(&mut film[..at].to_vec());
            let mut other = film.clone();
            other[at] ^= 0xFF;
            clear_film(&mut other);
        }
    }
}
