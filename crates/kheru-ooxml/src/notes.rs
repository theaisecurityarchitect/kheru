//! What cameras and programs note in photos and films besides what is seen
//! and heard: where and when they were taken, with what, by whom, and small
//! previews that may still show what was cut away. It is taken out before a
//! file is passed on.

use crate::error::Limits;
use crate::xml::{self, Element, Node};
use crate::{clip, image, svg};

/// The picture without such notes. What is seen stays byte for byte as it
/// is, and so do the colour profile, the resolution and how a photo is to be
/// turned when it is shown. A file of another
/// kind stays as it is; for an SVG there is [`plain_svg`]. Of one that
/// breaks off, what can be read stays.
pub fn plain_picture(data: Vec<u8>) -> Vec<u8> {
    plain_picture_or_less(data).0
}

/// As [`plain_picture`], and whether the file was gone through to its end.
/// A TIFF with more lists of entries than are followed, or with notes that
/// lie over each other again and again, may keep some of them: then it is
/// `false`, and whoever passes the picture on has to say so.
pub fn plain_picture_or_less(data: Vec<u8>) -> (Vec<u8>, bool) {
    let plain = if data.starts_with(&[0xFF, 0xD8]) {
        jpeg(&data)
    } else if data.starts_with(PNG) {
        png(&data)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        gif(&data)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        webp(&data)
    } else if let Some(plain) = tiff(&data) {
        return plain;
    } else {
        return (data, true);
    };
    // The same file again, if there was nothing to take out.
    let plain = if plain.len() == data.len() {
        data
    } else {
        plain
    };
    (plain, true)
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An Exif part that says nothing but how the picture is to be turned.
fn only_turned(how: u16) -> Option<Vec<u8>> {
    let how = u8::try_from(how).ok().filter(|o| (2..=8).contains(o))?;
    let mut out = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    out.extend([how, 0, 0, 0, 0, 0, 0]);
    Some(out)
}

fn webp(data: &[u8]) -> Vec<u8> {
    let mut out = data[..12].to_vec();
    let mut at = 12usize;
    while let Some(head) = data.get(at..at + 8) {
        let long = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let end = at.saturating_add(8).saturating_add(long);
        let end = end.saturating_add(long % 2).min(data.len());
        if matches!(
            &head[..4],
            b"VP8 " | b"VP8L" | b"VP8X" | b"ALPH" | b"ANIM" | b"ANMF" | b"ICCP"
        ) {
            let from = out.len();
            out.extend(&data[at..end]);
            // It says that there are notes; now there are none.
            if &head[..4] == b"VP8X"
                && let Some(flags) = out.get_mut(from + 8)
            {
                *flags &= !0x0C;
            }
        }
        at = end;
    }
    let long = (out.len() as u32).saturating_sub(8).to_le_bytes();
    out[4..8].copy_from_slice(&long);
    out
}

/// The lists of entries of a TIFF that are still to be gone through, each
/// with whether all in it are notes.
#[derive(Default)]
struct Lists {
    todo: Vec<(usize, bool)>,
    /// Those that were found, whether their turn has come or not.
    seen: std::collections::HashSet<(usize, bool)>,
    /// How often a list was named.
    named: usize,
    /// Whether one was left out.
    cut: bool,
}

/// The most lists of entries of a TIFF that are gone through.
const MAX_LISTS: usize = 1000;
/// How often a TIFF may name a list, also one that is known already.
const MAX_LISTS_NAMED: usize = 100 * MAX_LISTS;

impl Lists {
    /// Notes a list that the file names. It is counted here and not when
    /// its turn comes, and it waits only once: so no more wait than are
    /// gone through, however often a file names them. Says whether more
    /// may be named.
    fn add(&mut self, list: usize, all: bool) -> bool {
        if self.named >= MAX_LISTS_NAMED {
            self.cut = true;
            return false;
        }
        self.named += 1;
        if self.seen.contains(&(list, all)) {
            return true;
        }
        if self.seen.len() >= MAX_LISTS {
            self.cut = true;
            return true;
        }
        self.seen.insert((list, all));
        self.todo.push((list, all));
        true
    }
}

/// A TIFF, or a picture in the format of Windows that is built like one, with
/// its notes emptied where they stand, and whether that was all of them.
/// Nothing if it is another file.
fn tiff(data: &[u8]) -> Option<(Vec<u8>, bool)> {
    let little = match data.get(..4)? {
        b"II*\0" | b"II\xBC\x01" | b"II\xBC\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let mut out = data.to_vec();
    let short = |d: &[u8], at: usize| -> Option<u16> {
        let two = d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    };
    let word = |d: &[u8], at: usize| -> Option<usize> {
        let four = d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(four)
        } else {
            u32::from_be_bytes(four)
        } as usize)
    };
    // A file in which the lists go round in circles has an end as well, and
    // so has the work of emptying the same place again and again.
    let mut lists = Lists::default();
    lists.add(word(data, 4)?, false);
    let mut room = data.len().saturating_mul(2);
    while let Some((list, all)) = lists.todo.pop() {
        let Some(count) = short(data, list) else {
            continue;
        };
        let mut at = list.saturating_add(2);
        for _ in 0..count {
            let (Some(tag), Some(kind), Some(many)) =
                (short(data, at), short(data, at + 2), word(data, at + 4))
            else {
                break;
            };
            let place = at + 8;
            at += 12;
            let inner = matches!(tag, 0x8769 | 0x8825 | 0xA005);
            // Who, when, where and with what; notes of other programs; keys
            // of Windows; what is told about a page.
            let note = all
                || inner
                || matches!(
                    tag,
                    0x010D..=0x0110
                        | 0x011D
                        | 0x0131
                        | 0x0132
                        | 0x013B
                        | 0x013C
                        | 0x02BC
                        | 0x8298
                        | 0x83BB
                        | 0x8649
                        | 0x935C
                        | 0x9C9B..=0x9C9F
                        | 0xA430..=0xA435
                );
            if !note {
                // Further pictures of the same file.
                if tag == 0x014A {
                    let one = many == 1;
                    let from = if one { Some(place) } else { word(data, place) };
                    let from = from.unwrap_or(usize::MAX);
                    for i in 0..many.min(100) {
                        // Where one address lies outside, the next do too.
                        let Some(list) = word(data, from.saturating_add(i * 4)) else {
                            break;
                        };
                        if !lists.add(list, false) {
                            break;
                        }
                    }
                }
                continue;
            }
            if inner && let Some(list) = word(data, place) {
                lists.add(list, true);
            }
            let each = match kind {
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            let long = many.saturating_mul(each);
            let from = if long <= 4 {
                place
            } else {
                word(data, place).unwrap_or(usize::MAX)
            };
            // What an inner list holds goes; that there is one may stay.
            if inner {
                continue;
            }
            let to = from.saturating_add(long).min(data.len());
            if from < to && to - from <= room {
                room -= to - from;
                out[from..to].fill(0);
            } else if from < to {
                lists.cut = true;
            }
            if let Some(entry) = out.get_mut(place..place + 4)
                && from == place
            {
                entry.fill(0);
            }
        }
        if !all && let Some(next) = word(data, at).filter(|n| *n > 0) {
            lists.add(next, false);
        }
    }
    Some((out, !lists.cut))
}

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
            0xE1 if body.starts_with(b"Exif\0\0") => {
                if let Some(how) = image::turned(&body[6..]).and_then(only_turned) {
                    out.extend([0xFF, 0xE1, 0, how.len() as u8 + 8]);
                    out.extend(b"Exif\0\0");
                    out.extend(how);
                }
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
        } else if kind == b"eXIf"
            && let Some(how) = image::turned(&part[8..part.len() - 4]).and_then(only_turned)
        {
            out.extend((how.len() as u32).to_be_bytes());
            let tagged = [b"eXIf", &how[..]].concat();
            out.extend(&tagged);
            out.extend(crate::zip::crc32(&tagged).to_be_bytes());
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
    // The notes at the end stand one behind the other, some with nothing
    // between them. No honest file has many.
    let mut end = data.len();
    for _ in 0..MAX_ENDINGS {
        match ending(&data[start..end]) {
            Some(at) => end = start + at,
            None => break,
        }
    }
    if (start, end) == (0, data.len()) {
        data
    } else {
        data[start..end].to_vec()
    }
}

/// The most notes that are looked for at the end of a sound.
const MAX_ENDINGS: usize = 64;

/// Where the last note at the end of an MP3 begins, if there is one.
fn ending(sound: &[u8]) -> Option<usize> {
    let blank = |b: &u8| *b == 0 || b.is_ascii_whitespace();
    let solid = sound.iter().rposition(|b| !blank(b))? + 1;
    // A part of a fixed length that begins with a word, and behind which
    // there is nothing.
    let fixed = |word: &[u8], long: usize| {
        let last = sound.len().checked_sub(long)?;
        if sound[last..].starts_with(word) {
            return Some(last);
        }
        let first = solid.saturating_sub(long);
        let places = sound.get(first..last + word.len())?;
        let mut places = places.windows(word.len()).enumerate();
        // One kind has the name of the other within its own.
        let other = |at: usize| word == b"TAG" && sound[..first + at].ends_with(b"APE");
        let (at, _) = places.find(|(at, w)| *w == word && !other(*at))?;
        Some(first + at)
    };
    if let Some(at) = fixed(b"TAG", 128) {
        return Some(at);
    }
    if let Some(at) = fixed(b"APETAGEX", 32) {
        let foot = &sound[at..at + 32];
        let long = u32::from_le_bytes([foot[12], foot[13], foot[14], foot[15]]) as usize;
        let head = if foot[23] & 0x80 == 0 { 0 } else { 32 };
        return Some((at + 32).saturating_sub(long.max(32).saturating_add(head)));
    }
    if let Some(at) = fixed(b"3DI", 10) {
        let long = sound[at + 6..at + 10]
            .iter()
            .fold(0usize, |n, b| n << 7 | usize::from(b & 0x7F));
        return Some(at.saturating_sub(long + 10));
    }
    if let Some(at) = fixed(b"TAG+", 227) {
        return Some(at);
    }
    let sound = &sound[..solid];
    if sound.ends_with(b"LYRICS200") {
        let digits = sound.get(solid.checked_sub(15)?..solid - 9)?;
        let long: usize = std::str::from_utf8(digits).ok()?.parse().ok()?;
        return Some((solid - 15).saturating_sub(long));
    }
    if sound.ends_with(b"LYRICSEND") {
        // At most 5100 characters stand between the two words.
        let from = solid.saturating_sub(5200);
        let begin = sound[from..].windows(11).position(|w| w == b"LYRICSBEGIN");
        return begin.map(|at| from + at);
    }
    None
}

/// Where the notes behind a sound begin whose length was left open: pieces
/// with names that are known, which end where the file does.
fn behind_sound(sound: &[u8]) -> Option<usize> {
    let named = |at: usize| -> Option<usize> {
        let head = sound.get(at..at.checked_add(8)?)?;
        let known = match &head[..4] {
            b"LIST" => matches!(
                sound.get(at + 8..at + 12),
                Some(b"INFO" | b"adtl" | b"exif")
            ),
            b"id3 " | b"ID3 " | b"bext" | b"iXML" | b"_PMX" | b"axml" | b"cue " | b"smpl"
            | b"inst" | b"cart" | b"umid" | b"JUNK" | b"junk" | b"FLLR" | b"PAD " => true,
            _ => false,
        };
        let long = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let end = (at + 8).checked_add(long)?;
        (known && end <= sound.len()).then_some((end + long % 2).min(sound.len()))
    };
    (0..sound.len()).step_by(2).find(|at| {
        let mut at = *at;
        for _ in 0..MAX_ENDINGS {
            match named(at) {
                Some(end) if end == sound.len() => return true,
                Some(end) => at = end,
                None => return false,
            }
        }
        false
    })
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
        let open = sound && (long == 0 || long == u32::MAX as usize);
        if open && let Some(noted) = behind_sound(&data[at + 8..end]) {
            out.extend(b"data");
            out.extend((noted as u32).to_le_bytes());
            out.extend(&data[at + 8..at + 8 + noted]);
        } else if sound || matches!(&head[..4], b"fmt " | b"fact") {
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

/// Takes the notes out of a film or sound in an MP4 or QuickTime file: the
/// places they had become free space, so that nothing moves, and the times
/// and names in the parts that have to stay are emptied. Only the tracks with
/// what is seen and heard stay, and closed captions: the way a camera went,
/// the time of day and titles go with all they hold.
///
/// What a program wrote into the pictures or the sound itself is not found.
pub fn clear_film(data: &mut [u8]) {
    // Tracks of a film in fragments are needed by the parts that follow.
    let whole = boxes(data, 0, data.len()).all(|b| &b.kind != b"moof");
    let mut held = Held {
        // No honest film has more samples than bytes.
        left: data.len(),
        places: Vec::new(),
    };
    let mut at = 0;
    while let Some(b) = next_box(data, at, data.len()) {
        match &b.kind {
            b"moov" | b"moof" => clear_within(data, &b, whole, &mut held),
            b"ftyp" | b"styp" | b"mdat" | b"sidx" | b"ssix" | b"mfra" | b"wide" => {}
            _ => b.free(data),
        }
        at = b.end;
    }
    // Each place is emptied once, however often it is named.
    held.places.sort_unstable();
    let mut done = 0;
    for (from, to) in held.places {
        let (from, to) = (from.max(done), to.min(data.len()));
        if from < to {
            data[from..to].fill(0);
            done = to;
        }
    }
}

/// Whether a file is a film or sound [`clear_film`] can go through, also one
/// that is damaged at its end.
pub fn is_film(data: &[u8]) -> bool {
    clip::is_boxed(data) && boxes(data, 0, data.len()).any(|b| &b.kind == b"moov")
}

/// What the tracks that go hold, wherever it lies in the file.
struct Held {
    /// How many more samples are looked at.
    left: usize,
    /// Where they begin and end.
    places: Vec<(usize, usize)>,
}

/// A box of a film: what it is, where it begins, its content and its end.
struct Part {
    kind: [u8; 4],
    at: usize,
    start: usize,
    end: usize,
}

impl Part {
    fn free(&self, data: &mut [u8]) {
        data[self.at + 4..self.at + 8].copy_from_slice(b"free");
        data[self.start..self.end].fill(0);
    }

    /// Empties a part of the content, as far as there is one.
    fn empty(&self, data: &mut [u8], from: usize, to: usize) {
        let to = self.start.saturating_add(to).min(self.end);
        if let Some(part) = data.get_mut(self.start.saturating_add(from)..to) {
            part.fill(0);
        }
    }
}

/// The box at a place. Each is eight bytes or more, so going through them
/// takes no longer than the file is large.
fn next_box(data: &[u8], at: usize, end: usize) -> Option<Part> {
    let head = data.get(at..end)?.get(..8)?;
    let (start, long) = match number(head, 0)? {
        0 => (8, end - at),
        1 => {
            let long = data.get(at + 8..end)?.get(..8)?.try_into().ok()?;
            let long = usize::try_from(u64::from_be_bytes(long));
            (16, long.unwrap_or(usize::MAX))
        }
        n => (8, n as usize),
    };
    let next = at.checked_add(long)?;
    (long >= start && next <= end).then(|| Part {
        kind: [head[4], head[5], head[6], head[7]],
        at,
        start: at + start,
        end: next,
    })
}

fn boxes(data: &[u8], from: usize, end: usize) -> impl Iterator<Item = Part> {
    let mut at = from;
    std::iter::from_fn(move || {
        let b = next_box(data, at, end)?;
        at = b.end;
        Some(b)
    })
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    let four = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

/// The first box that is reached by a chain of kinds.
fn found(data: &[u8], outer: &Part, way: &[&[u8; 4]]) -> Option<Part> {
    let (first, rest) = way.split_first()?;
    let b = boxes(data, outer.start, outer.end).find(|b| b.kind == **first)?;
    if rest.is_empty() {
        Some(b)
    } else {
        found(data, &b, rest)
    }
}

/// What a track is about, such as `vide` or `soun`.
fn handler(data: &[u8], media: &Part) -> Option<[u8; 4]> {
    let b = found(data, media, &[b"hdlr"])?;
    data[b.start..b.end].get(8..12)?.try_into().ok()
}

/// The box that may hold a box others lie in. Films are built in this order
/// and no deeper, so going through them has an end.
fn holder(kind: &[u8; 4]) -> Option<&'static [u8; 4]> {
    Some(match kind {
        b"trak" => b"moov",
        b"traf" => b"moof",
        b"mdia" => b"trak",
        b"minf" => b"mdia",
        b"stbl" => b"minf",
        _ => return None,
    })
}

fn clear_within(data: &mut [u8], outer: &Part, whole: bool, held: &mut Held) {
    let mut at = outer.start;
    // Names are told from sounds only by what the track is about.
    let seen = &outer.kind == b"mdia" && handler(data, outer) == Some(*b"vide");
    while let Some(b) = next_box(data, at, outer.end) {
        at = b.end;
        match &b.kind {
            b"udta" | b"meta" | b"uuid" | b"free" | b"skip" => b.free(data),
            // Which other tracks belong to this one, such as its time of day.
            b"tref" if whole => b.free(data),
            b"trak" if whole && is_noted(data, &b) => {
                hold_samples(data, &b, held);
                b.free(data);
            }
            kind if holder(kind) == Some(&outer.kind) => clear_within(data, &b, whole, held),
            // In a place where no player looks for it.
            kind if holder(kind).is_some() => b.free(data),
            // When it was made and last changed, in 32 or in 64 bits.
            b"mvhd" | b"tkhd" | b"mdhd" => {
                let long = data[b.start..b.end].first() == Some(&1);
                b.empty(data, 4, if long { 20 } else { 12 });
            }
            b"hdlr" => b.empty(data, 24, usize::MAX),
            _ => {}
        }
    }
    if seen && let Some(b) = found(data, outer, &[b"minf", b"stbl", b"stsd"]) {
        // The maker and the name of the program, of each way of coding.
        let mut at = b.start.saturating_add(8);
        while let Some(way) = next_box(data, at, b.end) {
            way.empty(data, 12, 16);
            way.empty(data, 42, 74);
            at = way.end;
        }
    }
}

/// Whether a track holds something else than pictures, sound and captions.
fn is_noted(data: &[u8], track: &Part) -> bool {
    let media = found(data, track, &[b"mdia"]);
    let kind = media.and_then(|m| handler(data, &m));
    kind.is_none_or(|k| !matches!(&k, b"vide" | b"soun" | b"clcp" | b"auxv"))
}

/// Remembers where all that a track holds lies in the file.
fn hold_samples(data: &[u8], track: &Part, held: &mut Held) {
    let Some(table) = found(data, track, &[b"mdia", b"minf", b"stbl"]) else {
        return;
    };
    let list = |kind: &[u8; 4]| found(data, &table, &[kind]).map(|b| data[b.start..b.end].to_vec());
    let Some(sizes) = list(b"stsz").map(|t| (t, 32)).or_else(|| {
        let t = list(b"stz2")?;
        let bits = usize::from(*t.get(7)?);
        Some((t, bits))
    }) else {
        return;
    };
    let size = |n: usize| -> Option<usize> {
        let (t, bits) = &sizes;
        if n >= number(t, 8)? as usize {
            return None;
        }
        Some(match bits {
            32 => {
                let all = number(t, 4)?;
                let one = number(t, n.checked_mul(4)?.checked_add(12)?);
                if all == 0 {
                    one? as usize
                } else {
                    all as usize
                }
            }
            16 => usize::from(*t.get(12 + n * 2)?) << 8 | usize::from(*t.get(13 + n * 2)?),
            8 => usize::from(*t.get(12 + n)?),
            _ => usize::from(*t.get(12 + n / 2)? >> (if n.is_multiple_of(2) { 4 } else { 0 }) & 15),
        })
    };
    let (short, long) = (list(b"stco"), list(b"co64"));
    let place = |n: usize| -> Option<usize> {
        if let Some(t) = &short {
            return number(t, 8 + n * 4).map(|v| v as usize);
        }
        let t = long.as_ref()?;
        let eight = t.get(8 + n * 8..16 + n * 8)?.try_into().ok()?;
        usize::try_from(u64::from_be_bytes(eight)).ok()
    };
    let runs = list(b"stsc").unwrap_or_default();
    let Held { left, places } = held;
    let (mut run, mut sample) = (0usize, 0usize);
    'all: for chunk in 0.. {
        let Some(mut at) = place(chunk) else { break };
        let first = |r: usize| number(&runs, 8 + r * 12).map(|v| v as usize);
        while first(run + 1).is_some_and(|f| f <= chunk + 1) {
            run += 1;
        }
        let many = number(&runs, 12 + run * 12).unwrap_or(0);
        let begin = at;
        for _ in 0..many {
            let Some(long) = size(sample).filter(|s| *s < *left) else {
                places.push((begin, at));
                break 'all;
            };
            *left -= long.max(1);
            at = at.saturating_add(long);
            sample += 1;
        }
        places.push((begin, at));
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
    fn lists_of_a_tiff_wait_once_however_often_they_are_named() {
        let mut lists = Lists::default();
        for i in 0..MAX_LISTS_NAMED {
            assert!(lists.add(i % 7, false));
        }
        assert!(lists.todo.len() == 7 && !lists.cut);
        // Named once more than a file may.
        assert!(!lists.add(0, false) && lists.cut);
        // No more wait than are gone through.
        let mut lists = Lists::default();
        for i in 0..MAX_LISTS + 9 {
            lists.add(i / 2, i % 2 == 0);
        }
        assert!(lists.todo.len() == MAX_LISTS && lists.cut);
    }

    /// A TIFF of pages one behind the other, each with a note.
    fn pages(many: usize) -> Vec<u8> {
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        for page in 1..=many {
            out.extend(b"\x01\0\x0F\x01\x02\0\x04\0\0\0who\0");
            let next = if page < many { out.len() as u32 + 4 } else { 0 };
            out.extend(next.to_le_bytes());
        }
        out
    }

    #[test]
    fn a_tiff_with_more_than_is_gone_through_is_told_of() {
        let (plain, whole) = plain_picture_or_less(pages(MAX_LISTS));
        assert!(whole && !has(&plain, "who") && has(&pages(1), "who"));
        // One page more: its note stays, and that is said.
        let (plain, whole) = plain_picture_or_less(pages(MAX_LISTS + 1));
        assert!(!whole && has(&plain, "who"));
        // Entries that name the same further picture a hundred times each.
        let naming = |entries: u16| {
            let mut out = b"II*\0\x08\0\0\0".to_vec();
            out.extend(entries.to_le_bytes());
            let table = 14 + 12 * u32::from(entries);
            for _ in 0..entries {
                out.extend(b"\x4A\x01\x04\0\x64\0\0\0");
                out.extend(table.to_le_bytes());
            }
            out.extend([0; 4]);
            // The further picture lies behind the table and is empty.
            out.extend((table + 400).to_le_bytes().repeat(100));
            out.extend([0; 6]);
            plain_picture_or_less(out).1
        };
        let most = (MAX_LISTS_NAMED / 100) as u16;
        assert!(naming(most - 1) && !naming(most + 1));
        // Notes that lie over each other are emptied a few times, not more.
        let over = |entries: u16| {
            let mut out = b"II*\0\x08\0\0\0".to_vec();
            out.extend(entries.to_le_bytes());
            for _ in 0..entries {
                out.extend(b"\x0F\x01\x01\0\0\x01\0\0\x08\0\0\0");
            }
            out.extend([0; 4]);
            out.resize(300, 7);
            plain_picture_or_less(out).1
        };
        assert!(over(2) && !over(4));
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
            &[
                boxed(b"tkhd", b"t"),
                boxed(b"mdia", &boxed(b"hdlr", b"\0\0\0\0\0\0\0\0vide")),
                boxed(b"udta", b"name"),
            ]
            .concat(),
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

    fn boxed(kind: &[u8], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    fn track(kind: &[u8; 4], version: u8, at: u32, way: &[u8]) -> Vec<u8> {
        let mut head = vec![version, 0, 0, 1];
        head.extend(vec![0xAB; if version == 1 { 16 } else { 8 }]);
        head.extend([7; 20]);
        let hdlr = [&[0; 8][..], kind, &[0; 12], b"SECRET\0"].concat();
        let sizes = [0u32, 0, 2, 3, 4].map(u32::to_be_bytes).concat();
        let runs = [0u32, 1, 1, 2, 1].map(u32::to_be_bytes).concat();
        let places = [0u32, 1, at].map(u32::to_be_bytes).concat();
        let table = [
            boxed(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], way].concat()),
            boxed(b"stsz", &sizes),
            boxed(b"stsc", &runs),
            boxed(b"stco", &places),
        ];
        let minf = boxed(b"minf", &boxed(b"stbl", &table.concat()));
        let mdia = [boxed(b"mdhd", &head), boxed(b"hdlr", &hdlr), minf].concat();
        boxed(
            b"trak",
            &[boxed(b"tkhd", &head), boxed(b"mdia", &mdia)].concat(),
        )
    }

    #[test]
    fn times_names_and_tracks_of_notes_are_taken_out_of_a_film() {
        let mut way = vec![5; 78];
        way[12..16].copy_from_slice(b"FFMP");
        way[42..74].copy_from_slice(&[b"\x06SECRET".to_vec(), vec![0; 25]].concat());
        let way = boxed(b"avc1", &way);
        let sound = boxed(b"mp4a", &[6; 78]);
        let film = |version: u8, fillers: usize| {
            let head = boxed(b"ftyp", b"isom");
            let rest = boxed(b"mdat", b"pictureWHEREAHsound");
            let start = (head.len() + 8) as u32;
            let mut mvhd = vec![version, 0, 0, 0];
            mvhd.extend(vec![0xAB; if version == 1 { 16 } else { 8 }]);
            let moov = [
                boxed(b"mvhd", &mvhd),
                track(b"vide", version, start, &way),
                track(b"meta", version, start + 7, &boxed(b"mebx", b"SECRET")),
                track(b"soun", version, start + 14, &sound),
            ];
            let fill = boxed(b"free", b"").repeat(fillers);
            [head, rest, fill, boxed(b"moov", &moov.concat())].concat()
        };
        for (version, fillers) in [(0, 0), (1, 0), (0, 60_000)] {
            let noted = film(version, fillers);
            let mut plain = noted.clone();
            clear_film(&mut plain);
            assert_eq!(plain.len(), noted.len());
            for gone in ["SECRET", "FFMP", "WHEREAH", "\u{ab}"] {
                assert!(!has(&plain, gone), "{gone}");
            }
            assert!(!plain.contains(&0xAB) && has(&noted, "WHEREAH"));
            assert!(has(&plain, "picture") && has(&plain, "sound"));
            // The sound has numbers where a picture has its names.
            assert!(plain.windows(sound.len()).any(|w| w == sound));
            let count = |d: &[u8], k: &[u8]| d.windows(4).filter(|w| *w == k).count();
            assert_eq!((count(&noted, b"trak"), count(&plain, b"trak")), (3, 2));
            let mut again = plain.clone();
            clear_film(&mut again);
            assert!(again == plain);
        }
        let noted = film(0, 0);
        for at in 0..noted.len() {
            clear_film(&mut noted[..at].to_vec());
            for by in [0xFF, 0x01, 0x80] {
                let mut other = noted.clone();
                other[at] ^= by;
                clear_film(&mut other);
            }
        }
    }
}
