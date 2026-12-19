//! Sound and video files: which kind one is, how long it plays and how large
//! its picture is. Only the headers are read, nothing is decoded.
//!
//! The files are hostile input like any other: every length is checked, and
//! a film that only points to other files is refused, as a player would load
//! those from wherever they lie.

use crate::error::{Error, Result};

/// A kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Video in an MPEG-4 file.
    Mp4,
    /// Video in a QuickTime file.
    Mov,
    /// Sound in an MPEG-4 file.
    M4a,
    /// MP3.
    Mp3,
    /// WAVE.
    Wav,
}

impl Kind {
    /// The usual file extension, without a dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }

    /// The media type.
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::Mov => "video/quicktime",
            Self::M4a => "audio/mp4",
            Self::Mp3 => "audio/mpeg",
            Self::Wav => "audio/wav",
        }
    }

    /// Whether the file is an MP4 or a QuickTime file.
    pub fn is_boxed(self) -> bool {
        matches!(self, Self::Mov | Self::Mp4 | Self::M4a)
    }

    /// Whether there is something to see.
    pub fn is_video(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov)
    }
}

/// What is known about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// Its kind.
    pub kind: Kind,
    /// How long it plays in thousandths of a second, if the file says so.
    pub millis: Option<u32>,
    /// The width of the picture; 0 for sound.
    pub width: u32,
    /// The height of the picture; 0 for sound.
    pub height: u32,
    /// The short names of the encodings used, such as "avc1" and "mp4a".
    pub codecs: Vec<String>,
}

fn bad(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

/// Reads what a sound or video file is.
pub fn sniff(data: &[u8]) -> Result<Info> {
    if is_boxed(data) {
        return movie(data);
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
        return wave(data);
    }
    if data.starts_with(b"ID3") || frame(data, 0).is_some() {
        return mp3(data);
    }
    Err(bad(
        "not a sound or video file PowerPoint plays everywhere: MP4, MOV, M4A, MP3 or WAV",
    ))
}

/// The most boxes of a film that are looked at. A film in fragments has two
/// for every few seconds.
const MAX_BOXES: usize = 200_000;

/// What is wrong where the boxes of a film cannot be followed.
fn damaged(left: usize) -> Error {
    if left == 0 {
        bad(format!("the film has more than {MAX_BOXES} parts"))
    } else {
        bad("the film is cut off or damaged")
    }
}

/// The boxes of a film that lie directly in a piece of it.
struct Boxes<'a, 'n> {
    data: &'a [u8],
    left: &'n mut usize,
    /// Whether a box reached beyond the end.
    broken: bool,
    /// Whether these are the boxes of the file itself: only there one may
    /// reach to the end without saying how long it is.
    top: bool,
}

impl<'a> Boxes<'a, '_> {
    /// The next box: its name and what it holds.
    fn next(&mut self) -> Option<([u8; 4], &'a [u8])> {
        if self.data.len() < 8 {
            // Four bytes of nothing may end a list in QuickTime files.
            return None;
        }
        if *self.left == 0 {
            self.broken = true;
            return None;
        }
        *self.left -= 1;
        let name: [u8; 4] = self.data.get(4..8)?.try_into().ok()?;
        let (head, size) = match u32_at(self.data, 0)? {
            0 if self.top => (8, self.data.len() as u64),
            1 => match u64_at(self.data, 8) {
                Some(n) => (16, n),
                None => (16, u64::MAX),
            },
            n => (8, u64::from(n)),
        };
        if size < head as u64 || size > self.data.len() as u64 {
            self.broken = true;
            return None;
        }
        let (this, rest) = self.data.split_at(size as usize);
        self.data = rest;
        Some((name, &this[head..]))
    }
}

/// A time as thousandths of a second.
fn millis(duration: u64, scale: u32) -> Option<u32> {
    if scale == 0 || duration == 0 || duration == u64::MAX || duration == u64::from(u32::MAX) {
        return None;
    }
    u32::try_from(u128::from(duration) * 1000 / u128::from(scale)).ok()
}

/// What is found while the boxes of a film are read.
#[derive(Default)]
struct Film {
    millis: Option<u32>,
    size: Option<(u32, u32)>,
    video: bool,
    sound: bool,
    codecs: Vec<String>,
}

fn movie(data: &[u8]) -> Result<Info> {
    let (film, quicktime) = film(data, true)?;
    let Some(mut film) = film else {
        return Err(bad("the film has no list of what it holds"));
    };
    if !film.video && !film.sound {
        return Err(bad("the file holds neither sound nor video"));
    }
    let (width, height) = if film.video {
        film.size
            .ok_or_else(|| bad("the film does not say how large its picture is"))?
    } else {
        (0, 0)
    };
    film.codecs.sort();
    film.codecs.dedup();
    film.codecs.truncate(16);
    Ok(Info {
        kind: match (film.video, quicktime) {
            (true, true) => Kind::Mov,
            (true, false) => Kind::Mp4,
            (false, _) => Kind::M4a,
        },
        millis: film.millis,
        width,
        height,
        codecs: film.codecs,
    })
}

/// Follows all the boxes of a film, if it has a list of what it holds, and
/// says whether it is one of QuickTime. A film that leads to other files, or
/// may do so in a place that cannot be read, is an error. So is one that is
/// damaged behind that list, if it has to be `whole`.
fn film(data: &[u8], whole: bool) -> Result<(Option<Film>, bool)> {
    let mut left = MAX_BOXES;
    let mut film = Film::default();
    let mut quicktime = true;
    let mut top = Boxes {
        data,
        left: &mut left,
        broken: false,
        top: true,
    };
    let mut moov = None;
    while let Some((name, body)) = top.next() {
        match &name {
            b"ftyp" => quicktime = body.starts_with(b"qt  "),
            b"moov" if moov.is_some() => {
                return Err(bad("the film has more than one list of what it holds"));
            }
            b"moov" => moov = Some(body),
            _ => {}
        }
    }
    if top.broken && (whole || moov.is_none()) {
        return Err(damaged(*top.left));
    }
    let Some(moov) = moov else {
        return Ok((None, quicktime));
    };
    read_moov(moov, &mut left, &mut film)?;
    Ok((Some(film), quicktime))
}

/// Whether a file is one a player would take for a film in boxes.
pub fn is_boxed(data: &[u8]) -> bool {
    matches!(
        data.get(4..8),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot")
    )
}

/// Makes sure that a sound or film somebody else put into a document does
/// not make a player load something from another place: that it is no list of
/// addresses, and no film that points to other files. A film whose boxes
/// cannot be followed could do so, so it is an error too. Other kinds of
/// files are not looked into.
pub fn stays_here(data: &[u8]) -> Result<()> {
    if is_boxed(data) {
        return film(data, false).map(|_| ());
    }
    if is_known(data) {
        return Ok(());
    }
    if is_text(data) || names_addresses(data) {
        return Err(bad(
            "text stands where a sound or film should be, as in a list of addresses",
        ));
    }
    Ok(())
}

/// Whether data begins as the usual sounds and films do.
fn is_known(data: &[u8]) -> bool {
    const STARTS: [&[u8]; 12] = [
        b"ID3",
        b"OggS",
        b"fLaC",
        b"MThd",
        b"FLV\x01",
        b"#!AMR\n",
        b"#!AMR-WB\n",
        b"\x1A\x45\xDF\xA3",
        b"\x30\x26\xB2\x75\x8E\x66\xCF\x11",
        b"\x00\x00\x01\xBA",
        b"\x00\x00\x01\xB3",
        b".snd\x00",
    ];
    let form = |name: &[u8], kinds: &[&[u8]]| {
        data.starts_with(name) && data.get(8..12).is_some_and(|k| kinds.contains(&k))
    };
    STARTS.iter().any(|s| data.starts_with(s))
        || form(b"RIFF", &[b"WAVE", b"AVI ", b"RMID"])
        || form(b"FORM", &[b"AIFF", b"AIFC"])
        // A frame of MPEG audio. The mark of UTF-16 looks like one of a kind
        // nobody uses.
        || matches!(data, [0xFF, b, ..] if b & 0xE0 == 0xE0 && *b < 0xFE)
}

/// Whether data is plain text. Letters of other scripts may stand among it.
fn is_text(data: &[u8]) -> bool {
    let start = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let start = start.get(..start.len().min(512)).unwrap_or(start);
    let plain = start.iter().filter(|b| b.is_ascii()).count();
    plain * 2 > start.len()
        && start
            .iter()
            .all(|b| !b.is_ascii_control() || b.is_ascii_whitespace())
}

/// Whether the beginning of data holds what lists of addresses hold, in
/// letters of one or of two bytes.
fn names_addresses(data: &[u8]) -> bool {
    const SIGNS: [&[u8]; 8] = [
        b"://",
        b"#extm3u",
        b"#extinf",
        b"<asx",
        b"<smil",
        b"[playlist",
        b"[reference",
        b"<?wpl",
    ];
    if matches!(data, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) {
        return true;
    }
    let start = data.get(..data.len().min(65_536)).unwrap_or(data);
    let letters: Vec<u8> = start
        .iter()
        .filter(|b| **b != 0)
        .map(u8::to_ascii_lowercase)
        .collect();
    SIGNS
        .iter()
        .any(|s| letters.windows(s.len()).any(|w| w == *s))
}

const ELSEWHERE: &str = "the film points to other files, which are not handed over with it";

fn read_moov(moov: &[u8], left: &mut usize, film: &mut Film) -> Result<()> {
    let mut boxes = Boxes {
        data: moov,
        left,
        broken: false,
        top: false,
    };
    while let Some((name, body)) = boxes.next() {
        match &name {
            b"mvhd" => {
                let newer = body.first() == Some(&1);
                let (scale, duration) = if newer {
                    (u32_at(body, 20), u64_at(body, 24))
                } else {
                    (u32_at(body, 12), u32_at(body, 16).map(u64::from))
                };
                film.millis = scale.zip(duration).and_then(|(s, d)| millis(d, s));
            }
            b"trak" => read_track(body, boxes.left, film)?,
            // A list of films to choose from, and a packed list.
            b"rmra" => return Err(bad(ELSEWHERE)),
            b"cmov" => return Err(bad("films with a packed list are not read")),
            _ => {}
        }
    }
    if boxes.broken {
        return Err(damaged(*boxes.left));
    }
    Ok(())
}

fn read_track(track: &[u8], left: &mut usize, film: &mut Film) -> Result<()> {
    let mut size = None;
    let mut handler = [0; 4];
    // Boxes that hold others are opened one after the other.
    let mut todo = vec![track];
    while let Some(data) = todo.pop() {
        let mut boxes = Boxes {
            data,
            left,
            broken: false,
            top: false,
        };
        while let Some((name, body)) = boxes.next() {
            match &name {
                b"mdia" | b"minf" | b"stbl" | b"dinf" => todo.push(body),
                b"tkhd" => {
                    let from = if body.first() == Some(&1) { 52 } else { 40 };
                    let fixed = |at: usize| u32_at(body, at).map(|v| v >> 16);
                    if let (Some(w), Some(h), Some(a)) =
                        (fixed(from + 36), fixed(from + 40), u32_at(body, from))
                    {
                        // A film made with a phone held upright is turned.
                        size = Some(if a == 0 { (h, w) } else { (w, h) });
                    }
                }
                // The handler of the media comes before that of the data.
                b"hdlr" if handler == [0; 4] => {
                    if let Some(kind) = body.get(8..12) {
                        handler.copy_from_slice(kind);
                    }
                }
                b"dref" => {
                    let Some(entries) = body.get(8..) else {
                        return Err(bad("the film is cut off or damaged"));
                    };
                    let mut list = Boxes {
                        data: entries,
                        left: boxes.left,
                        broken: false,
                        top: false,
                    };
                    while let Some((_, entry)) = list.next() {
                        // The last bit says that the data lies in this file.
                        if entry.get(3).is_none_or(|flags| flags & 1 == 0) {
                            return Err(bad(ELSEWHERE));
                        }
                    }
                    if list.broken {
                        return Err(damaged(*list.left));
                    }
                }
                b"stsd" => {
                    if matches!(&handler, b"vide" | b"soun")
                        && let Some(name) = body.get(12..16)
                        && name.iter().all(u8::is_ascii_graphic)
                        && film.codecs.len() < 1000
                    {
                        film.codecs.push(String::from_utf8_lossy(name).into_owned());
                    }
                }
                _ => {}
            }
        }
        if boxes.broken {
            return Err(damaged(*boxes.left));
        }
    }
    match &handler {
        b"vide" => {
            film.video = true;
            if film.size.is_none() {
                film.size =
                    size.filter(|(w, h)| (1..=16_384).contains(w) && (1..=16_384).contains(h));
            }
        }
        b"soun" => film.sound = true,
        _ => {}
    }
    Ok(())
}

fn wave(data: &[u8]) -> Result<Info> {
    let le32 = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
    };
    let mut at = 12usize;
    let mut format = None;
    let mut millis_ = None;
    for _ in 0..1000 {
        let (Some(name), Some(size)) = (data.get(at..at + 4), le32(at + 4)) else {
            break;
        };
        let body = at + 8;
        match name {
            b"fmt " => {
                let (Some(tag), Some(rate)) = (data.get(body..body + 2), le32(body + 8)) else {
                    break;
                };
                format = Some((u16::from_le_bytes([tag[0], tag[1]]), rate));
            }
            b"data" => {
                // A recorder that was stopped may have left the length open.
                let there = (data.len() - body.min(data.len())) as u64;
                let size = match size {
                    0 => there,
                    n => u64::from(n).min(there),
                };
                if let Some((_, rate)) = format {
                    millis_ = millis(size, rate);
                }
                break;
            }
            _ => {}
        }
        // Pieces begin at even places.
        at = match body.checked_add(size as usize + (size as usize & 1)) {
            Some(next) => next,
            None => break,
        };
    }
    let Some((tag, _)) = format else {
        return Err(bad("the sound file does not say how it is written"));
    };
    if millis_.is_none() {
        return Err(bad("the sound file holds no sound"));
    }
    Ok(Info {
        kind: Kind::Wav,
        millis: millis_,
        width: 0,
        height: 0,
        codecs: vec![
            match tag {
                1 | 3 | 0xFFFE => "pcm",
                _ => "other",
            }
            .to_owned(),
        ],
    })
}

/// A frame of an MP3: its length in bytes and its time in units of
/// 1 / 14 112 000 of a second, which all rates divide evenly.
fn frame(d: &[u8], at: usize) -> Option<(usize, u64)> {
    let head = u32_at(d, at)?;
    if head >> 21 != 0x7FF {
        return None;
    }
    // Version: 3 is MPEG 1, 2 is MPEG 2, 0 is MPEG 2.5. Layer: 1 is III.
    let (version, layer) = (head >> 19 & 3, head >> 17 & 3);
    let (rate, sampling) = ((head >> 12 & 15) as usize, (head >> 10 & 3) as usize);
    if version == 1 || layer != 1 || rate == 0 || rate == 15 || sampling == 3 {
        return None;
    }
    const FIRST: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const OTHER: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let hertz = [44_100u32, 48_000, 32_000][sampling]
        / match version {
            3 => 1,
            2 => 2,
            _ => 4,
        };
    let (kilobits, samples) = if version == 3 {
        (FIRST[rate], 1152u32)
    } else {
        (OTHER[rate], 576)
    };
    let padding = head >> 9 & 1;
    let length = samples / 8 * kilobits * 1000 / hertz + padding;
    Some((
        length as usize,
        u64::from(samples) * 14_112_000 / u64::from(hertz),
    ))
}

/// How many bytes of an MP3 are searched for the next frame altogether.
const SEARCH: usize = 1 << 20;

/// The next place where two frames follow each other.
fn next_frame(data: &[u8], at: usize, search: &mut usize) -> Option<usize> {
    let mut next = at;
    while *search > 0 && next + 4 <= data.len() {
        *search -= 1;
        next += 1;
        if let Some((length, _)) = frame(data, next) {
            let after = next + length.max(4);
            if after >= data.len() || frame(data, after).is_some() {
                return Some(next);
            }
        }
    }
    None
}

/// Whether what stands after the last frame is no sound: what is said about
/// the piece, or next to nothing.
fn is_ending(rest: &[u8]) -> bool {
    rest.len() < 4096
        || [&b"TAG"[..], b"APETAGEX", b"LYRICS", b"ID3"]
            .iter()
            .any(|name| rest.starts_with(name))
        || rest.iter().all(|b| *b == 0)
}

/// Where what is said about the piece at the beginning of an MP3 ends. May
/// lie behind the end of one that is cut off.
pub(crate) fn tags(data: &[u8]) -> usize {
    let mut at = 0usize;
    while data.get(at..at.saturating_add(3)) == Some(b"ID3") {
        let Some(head) = data.get(at..at + 10) else {
            return data.len();
        };
        let size = head[6..]
            .iter()
            .fold(0usize, |n, b| n << 7 | usize::from(b & 0x7F));
        // The beginning may be said once more at the end.
        let foot = if head[5] & 0x10 == 0 { 0 } else { 10 };
        at = at.saturating_add(10 + size + foot);
    }
    at
}

fn mp3(data: &[u8]) -> Result<Info> {
    let mut at = tags(data);
    // Some programs leave zeros after it.
    let gap = data
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take(1 << 16)
        .take_while(|b| **b != 0xFF)
        .count();
    at = at.saturating_add(gap);
    let mut time = 0u64;
    let mut frames = 0u64;
    // Damaged places are passed over; how long the sound is stays open when
    // much of the file could not be followed.
    let mut search = SEARCH;
    let mut passed = 0usize;
    let known = loop {
        let Some((length, ticks)) = frame(data, at) else {
            match next_frame(data, at, &mut search) {
                Some(next) if frames > 0 => {
                    passed += next - at;
                    at = next;
                    continue;
                }
                _ => {
                    break is_ending(data.get(at..).unwrap_or_default());
                }
            }
        };
        // The first one may only hold a table of the others.
        let table = frames == 0 && {
            let body = data.get(at..at.saturating_add(length)).unwrap_or_default();
            body.windows(4)
                .take(200)
                .any(|w| w == b"Xing" || w == b"Info" || w == b"VBRI")
        };
        if !table {
            time += ticks;
        }
        frames += 1;
        at += length.max(4);
    };
    if frames < 2 && at < data.len() || frames == 0 {
        return Err(bad("not an MP3 file, or a damaged one"));
    }
    Ok(Info {
        kind: Kind::Mp3,
        millis: u32::try_from(time / 14_112)
            .ok()
            .filter(|m| *m > 0 && known && passed < 4096),
        width: 0,
        height: 0,
        codecs: vec!["mp3".to_owned()],
    })
}

/// The size of a still picture that stands for a film, at most this wide
/// and high and with its proportions.
pub fn fitted(width: u32, height: u32, most: u32) -> (u32, u32) {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let by = f64::from(most) / w.max(h);
    (
        ((w * by).round() as u32).max(1),
        ((h * by).round() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out
    }

    fn track(kind: &[u8; 4], codec: &[u8; 4], local: u8, turned: bool) -> Vec<u8> {
        let mut tkhd = vec![0; 84];
        let (a, b) = if turned {
            (0u32, 0x10000u32)
        } else {
            (0x10000, 0)
        };
        tkhd[40..44].copy_from_slice(&a.to_be_bytes());
        tkhd[44..48].copy_from_slice(&b.to_be_bytes());
        tkhd[76..80].copy_from_slice(&(640u32 << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(360u32 << 16).to_be_bytes());
        let mut hdlr = vec![0; 24];
        hdlr[8..12].copy_from_slice(kind);
        let mut dref = vec![0, 0, 0, 0, 0, 0, 0, 1];
        dref.extend(boxed(b"url ", &[0, 0, 0, local]));
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 16];
        stsd.extend_from_slice(codec);
        stsd.extend([0; 8]);
        let minf = boxed(
            b"minf",
            &[
                boxed(b"dinf", &boxed(b"dref", &dref)),
                boxed(b"stbl", &boxed(b"stsd", &stsd)),
            ]
            .concat(),
        );
        let mdia = boxed(b"mdia", &[boxed(b"hdlr", &hdlr), minf].concat());
        boxed(b"trak", &[boxed(b"tkhd", &tkhd), mdia].concat())
    }

    /// A film of 2.5 seconds without a picture that could be shown.
    fn film(brand: &[u8; 4], tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut mvhd = vec![0; 100];
        mvhd[12..16].copy_from_slice(&600u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&1500u32.to_be_bytes());
        let moov = [boxed(b"mvhd", &mvhd), tracks.concat()].concat();
        [
            boxed(b"ftyp", &[&brand[..], &[0; 4]].concat()),
            boxed(b"mdat", &[0; 10]),
            boxed(b"moov", &moov),
        ]
        .concat()
    }

    #[test]
    fn films_say_their_size_and_length() {
        let both = [
            track(b"vide", b"avc1", 1, false),
            track(b"soun", b"mp4a", 1, false),
        ];
        let info = sniff(&film(b"isom", &both)).unwrap();
        assert_eq!(
            (info.kind, info.millis, info.width, info.height),
            (Kind::Mp4, Some(2500), 640, 360)
        );
        assert_eq!(info.codecs, ["avc1", "mp4a"]);
        assert_eq!(sniff(&film(b"qt  ", &both)).unwrap().kind, Kind::Mov);
        let sound = sniff(&film(b"M4A ", &both[1..])).unwrap();
        assert_eq!((sound.kind, sound.width), (Kind::M4a, 0));
        let upright = sniff(&film(b"isom", &[track(b"vide", b"avc1", 1, true)])).unwrap();
        assert_eq!((upright.width, upright.height), (360, 640));
    }

    #[test]
    fn films_that_lead_elsewhere_are_refused() {
        let away = film(b"qt  ", &[track(b"vide", b"avc1", 0, false)]);
        assert!(
            sniff(&away)
                .unwrap_err()
                .to_string()
                .contains("other files")
        );
        let list = boxed(b"moov", &boxed(b"rmra", &[0; 8]));
        assert!(
            sniff(&list)
                .unwrap_err()
                .to_string()
                .contains("other files")
        );
    }

    #[test]
    fn mp3_is_counted_frame_by_frame() {
        // 128 kbit/s at 44 100 Hz: 417 bytes and 26 ms each.
        let mut one = vec![0xFF, 0xFB, 0x90, 0x00];
        one.resize(417, 0);
        let mut data = b"ID3\x04\0\0\0\0\0\x05hello".to_vec();
        data.extend(one.repeat(100));
        let info = sniff(&data).unwrap();
        assert_eq!((info.kind, info.millis), (Kind::Mp3, Some(2612)));
    }

    #[test]
    fn mp3_with_a_gap_is_followed() {
        let mut one = vec![0xFF, 0xFB, 0x90, 0x00];
        one.resize(417, 0);
        let half = one.repeat(50);
        let gap = [half.clone(), vec![0; 50], half.clone()].concat();
        assert_eq!(sniff(&gap).unwrap().millis, Some(2612));
        // What cannot be followed leaves the length open.
        let hole = [half.clone(), vec![0; 900_000], half.clone()].concat();
        assert_eq!(sniff(&hole).unwrap().millis, None);
        let lost = [half.clone(), vec![7; 50_000]].concat();
        assert_eq!(sniff(&lost).unwrap().millis, None);
        let tagged = [half, b"TAG".to_vec(), vec![b'x'; 125]].concat();
        assert_eq!(sniff(&tagged).unwrap().millis, Some(1306));
    }

    #[test]
    fn nothing_hides_behind_a_second_list_or_an_open_box() {
        let good = film(b"isom", &[track(b"vide", b"avc1", 1, false)]);
        let away = track(b"vide", b"avc1", 0, false);
        let second = [good.clone(), boxed(b"moov", &away)].concat();
        assert!(
            sniff(&second)
                .unwrap_err()
                .to_string()
                .contains("more than one")
        );
        let mut open = boxed(b"free", &[]);
        open[..4].fill(0);
        open.extend(away);
        let hidden = film(b"isom", &[track(b"vide", b"avc1", 1, false), open]);
        assert!(sniff(&hidden).is_err());
        // Too many parts are told as what they are.
        let many = [good, boxed(b"free", &[]).repeat(MAX_BOXES)].concat();
        assert!(sniff(&many).unwrap_err().to_string().contains("parts"));
    }

    #[test]
    fn wave_is_reckoned() {
        let mut data = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        data.extend(8000u32.to_le_bytes());
        data.extend(16_000u32.to_le_bytes());
        data.extend([2, 0, 16, 0]);
        data.extend(b"data");
        data.extend(8000u32.to_le_bytes());
        data.resize(data.len() + 8000, 0);
        assert_eq!(sniff(&data).unwrap().millis, Some(500));
        // A recorder that was stopped leaves the length open in two ways.
        let at = data.len() - 8004;
        for open in [0u32, u32::MAX] {
            data[at..at + 4].copy_from_slice(&open.to_le_bytes());
            assert_eq!(sniff(&data).unwrap().millis, Some(500));
        }
    }

    #[test]
    fn damaged_files_do_no_harm() {
        let whole = film(
            b"isom",
            &[
                track(b"vide", b"avc1", 1, false),
                track(b"soun", b"mp4a", 1, false),
            ],
        );
        for end in 0..whole.len() {
            let _ = sniff(&whole[..end]);
        }
        for at in 0..whole.len() {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut data = whole.clone();
                data[at] = value;
                let _ = sniff(&data);
            }
        }
        for head in [
            &b"ID3"[..],
            b"RIFF\0\0\0\0WAVE",
            b"\xFF\xFB\x90",
            b"\0\0\0\x01moov",
        ] {
            let _ = sniff(head);
        }
        assert!(sniff(b"GIF89a").is_err());
    }
}
