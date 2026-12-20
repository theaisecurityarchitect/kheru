//! Sound and video: which file plays when, how it looks while it does not
//! play, and the timeline entries that start it.

use kheru_ooxml::clip::{self, Info};
use kheru_ooxml::color::{Color, Rgb, SchemeColor};
use kheru_ooxml::image;
use kheru_ooxml::subtitles::{MAX_BYTES, Subtitles};
use kheru_ooxml::text::is_lang;

use crate::layout::Builder;
use crate::model::{Align, AudioEl, ClipStart, Mask, Picture, Playing, Slides, Subtitle, VideoEl};
use crate::motion::{Effect, Start};
use crate::scene::{Rect, Shape, ShapeKind};
use crate::values::Paint;

/// A sound or video file, checked and ready to embed.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// The bytes.
    pub data: Vec<u8>,
    /// What it is.
    pub info: Info,
}

/// Subtitles of a film, checked and ready to embed.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// The text, as WebVTT.
    pub data: Vec<u8>,
    /// The language.
    pub lang: String,
    /// What the list of PowerPoint calls them.
    pub label: String,
}

/// How a clip plays on a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    /// Where it comes from.
    pub source: Source,
    /// Whether there is something to see.
    pub video: bool,
    /// How loud, in thousandths of a percent.
    pub volume: u32,
    /// Without sound.
    pub muted: bool,
    /// From the beginning again until it is stopped.
    pub looped: bool,
    /// Back to the first picture at the end.
    pub rewind: bool,
    /// What is left out at the beginning and at the end, in thousandths of
    /// a second.
    pub trim: [u32; 2],
    /// How long it takes to become as loud or as bright as it is, and to
    /// fade away, in thousandths of a second.
    pub fade: [u32; 2],
    /// How long it plays once, if that is known.
    pub millis: Option<u32>,
    /// A video that fills the screen while it plays.
    pub full_screen: bool,
    /// On how many slides a sound goes on.
    pub slides: u32,
    /// Whether the slide starts it, and not only a click on it.
    pub started: bool,
    /// Not to be seen while the slide is presented.
    pub hidden: bool,
    /// The subtitles of a film.
    pub tracks: Vec<Track>,
    /// Whether there is something to hear.
    pub heard: bool,
}

/// Where a sound or a film comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A file, as an index into the scene's clips.
    File(usize),
    /// An address on the web that the slide names, and Kheru never opens.
    Web(String),
}

/// The most bookmarks of one clip.
pub(crate) const MAX_BOOKMARKS: usize = 200;

/// The address a film on the web is played from within a slide, for the
/// places PowerPoint plays films from. `None` for any other address.
pub(crate) fn web_film(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("https://")?;
    if rest.len() > 500 || !rest.is_ascii() {
        return None;
    }
    let rest = rest.split('#').next()?;
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut steps = place.trim_end_matches('/').split('/');
    let host = steps.next()?.to_ascii_lowercase();
    let steps: Vec<&str> = steps.collect();
    let asked = |key: &str| {
        let pair = query.split('&').filter_map(|p| p.split_once('='));
        pair.filter(|(k, _)| *k == key).map(|(_, v)| v).next()
    };
    let word = |s: &str, most: usize, more: &str| {
        (1..=most).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || more.as_bytes().contains(&b))
    };
    match host.as_str() {
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "youtu.be"
        | "www.youtube-nocookie.com"
        | "youtube-nocookie.com" => {
            let id = match steps[..] {
                [id] if host == "youtu.be" => id,
                ["watch"] => asked("v")?,
                ["embed" | "shorts" | "live" | "v", id] => id,
                _ => return None,
            };
            if !word(id, 20, "-_") {
                return None;
            }
            let mut out = format!("https://www.youtube.com/embed/{id}?feature=oembed");
            for key in ["start", "end"] {
                if let Some(n) = asked(key).filter(|n| word(n, 6, "") && n.parse::<u32>().is_ok()) {
                    out.push_str(&format!("&{key}={n}"));
                }
            }
            Some(out)
        }
        "vimeo.com" | "www.vimeo.com" | "player.vimeo.com" => {
            let (id, hash) = match steps[..] {
                ["video", id] | [id] => (id, asked("h")),
                [id, hash] => (id, Some(hash)),
                _ => return None,
            };
            if !word(id, 20, "") || id.parse::<u64>().is_err() {
                return None;
            }
            match hash {
                Some(h) if !word(h, 40, "") => None,
                Some(h) => Some(format!("https://player.vimeo.com/video/{id}?h={h}")),
                None => Some(format!("https://player.vimeo.com/video/{id}")),
            }
        }
        "ted.com" | "www.ted.com" | "embed.ted.com" => match steps[..] {
            ["talks", name] if word(name, 200, "-_") => {
                Some(format!("https://embed.ted.com/talks/{name}"))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The most subtitles of one film.
const MAX_TRACKS: usize = 40;

/// What a language calls itself, with the region if there is one.
fn own_name(lang: &str) -> String {
    const NAMES: [(&str, &str); 42] = [
        ("ar", "العربية"),
        ("bg", "Български"),
        ("bs", "Bosanski"),
        ("ca", "Català"),
        ("cs", "Čeština"),
        ("da", "Dansk"),
        ("de", "Deutsch"),
        ("el", "Ελληνικά"),
        ("en", "English"),
        ("es", "Español"),
        ("et", "Eesti"),
        ("fa", "فارسی"),
        ("fi", "Suomi"),
        ("fr", "Français"),
        ("ga", "Gaeilge"),
        ("he", "עברית"),
        ("hi", "हिन्दी"),
        ("hr", "Hrvatski"),
        ("hu", "Magyar"),
        ("id", "Bahasa Indonesia"),
        ("is", "Íslenska"),
        ("it", "Italiano"),
        ("ja", "日本語"),
        ("ko", "한국어"),
        ("lt", "Lietuvių"),
        ("lv", "Latviešu"),
        ("mk", "Македонски"),
        ("nb", "Norsk bokmål"),
        ("nl", "Nederlands"),
        ("no", "Norsk"),
        ("pl", "Polski"),
        ("pt", "Português"),
        ("ro", "Română"),
        ("ru", "Русский"),
        ("sk", "Slovenčina"),
        ("sl", "Slovenščina"),
        ("sq", "Shqip"),
        ("sr", "Српски"),
        ("sv", "Svenska"),
        ("tr", "Türkçe"),
        ("uk", "Українська"),
        ("zh", "中文"),
    ];
    let (main, rest) = lang.split_once('-').unwrap_or((lang, ""));
    match NAMES.iter().find(|(tag, _)| main.eq_ignore_ascii_case(tag)) {
        Some((_, name)) if rest.is_empty() => (*name).to_owned(),
        Some((_, name)) => format!("{name} ({rest})"),
        None => lang.to_owned(),
    }
}

/// The number that stands for all slides that follow.
const ALL_SLIDES: u32 = 999;

/// The longest side of a picture Kheru draws for a film, and the side of
/// the one it draws for a sound.
const POSTER_SIDE: u32 = 960;
const SOUND_SIDE: u32 = 256;

/// The part of an edge a pixel covers, from how far inside it lies.
fn cover(inside: f64) -> f64 {
    (inside + 0.5).clamp(0.0, 1.0)
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [0, 1, 2].map(|i| (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t).round() as u8)
}

/// How far a point lies inside a triangle or another outline whose corners
/// turn clockwise; less than zero outside.
fn inside(corners: &[(f64, f64)], x: f64, y: f64) -> f64 {
    (0..corners.len())
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            (dx * (y - a.1) - dy * (x - a.0)) / dx.hypot(dy).max(1.0e-9)
        })
        .fold(f64::INFINITY, f64::min)
}

/// A dark picture with the sign for playing, in the proportions of a film.
fn film_picture(width: u32, height: u32, dark: Rgb, light: Rgb) -> Vec<u8> {
    let (w, h) = clip::fitted(width, height, POSTER_SIDE);
    let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    let r = (cx.min(cy) * 0.34).max(1.0);
    let sign = [(-0.3, -0.48), (0.52, 0.0), (-0.3, 0.48)].map(|(x, y)| (x * r, y * r));
    image::draw_png(w, h, |x, y| {
        let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
        let round = cover(r - dx.hypot(dy));
        let play = cover(inside(&sign, dx, dy));
        let [r, g, b] = mix(mix(dark, light, round), dark, play);
        [r, g, b, 255]
    })
}

/// A loudspeaker on a ground of one colour.
fn sound_picture(ground: Rgb, ink: Rgb) -> Vec<u8> {
    let unit = f64::from(SOUND_SIDE) / 24.0;
    let thick = 0.75;
    // Drawn in a field of 24 by 24.
    let body = [(6.6, 10.0), (9.2, 10.0), (9.2, 14.0), (6.6, 14.0)];
    let cone = [(8.6, 10.2), (12.2, 7.2), (12.2, 16.8), (8.6, 13.8)];
    image::draw_png(SOUND_SIDE, SOUND_SIDE, |px, py| {
        let (x, y) = ((f64::from(px) + 0.5) / unit, (f64::from(py) + 0.5) / unit);
        let wave = |r: f64| {
            let (dx, dy) = (x - 12.4, y - 12.0);
            let far = dx.hypot(dy);
            // An eighth of a turn up and down, with round ends.
            if dx > 0.0 && dy.abs() <= dx {
                thick - (far - r).abs()
            } else {
                let end = r * std::f64::consts::FRAC_1_SQRT_2;
                thick - (dx - end).hypot(dy.abs() - end)
            }
        };
        let in_it = inside(&body, x, y)
            .max(inside(&cone, x, y))
            .max(wave(2.6))
            .max(wave(5.4));
        let [r, g, b] = mix(ground, ink, cover(in_it * unit));
        [r, g, b, 255]
    })
}

/// The codes of encodings every PowerPoint of today plays.
fn plays_everywhere(codec: &str) -> bool {
    matches!(codec, "avc1" | "avc3" | "mp4a" | "mp3" | "pcm")
}

/// The codes of encodings of sound that films have.
fn is_sound(codec: &str) -> bool {
    matches!(
        codec,
        "mp4a"
            | "mp3"
            | "pcm"
            | ".mp3"
            | "alac"
            | "ac-3"
            | "ec-3"
            | "Opus"
            | "fLaC"
            | "sowt"
            | "twos"
            | "lpcm"
            | "in24"
            | "in32"
            | "fl32"
            | "fl64"
            | "ulaw"
            | "alaw"
            | "samr"
    )
}

impl Builder<'_> {
    /// Finds a sound or video file among the files handed over, checks it
    /// and remembers it.
    fn load_clip(&mut self, src: &str, path: &str, video: bool) -> Option<usize> {
        if let Some(i) = self.clip_index.get(src) {
            return (*i != crate::parts::FAILED).then_some(*i);
        }
        self.clip_index.insert(src.to_owned(), crate::parts::FAILED);
        self.tried.push((true, src.to_owned()));
        let most = self.limits.max_clip_bytes;
        let address = if video {
            "data:video/mp4"
        } else {
            "data:audio/mpeg"
        };
        let mut data = self.bytes(src, path, most, "a sound or video file", address)?;
        self.make_room(data.len(), path)?;
        let info = match clip::sniff(&data) {
            Ok(info) => info,
            Err(e) => {
                let hint = image::sniff(&data, self.limits.max_picture_side, &self.limits.package)
                    .is_ok()
                    .then_some("this is a picture: use {\"type\": \"picture\"}");
                self.error(path, e.to_string(), hint);
                return None;
            }
        };
        if info.kind.is_boxed() {
            kheru_ooxml::notes::clear_film(&mut data);
        } else {
            data = kheru_ooxml::notes::plain_sound(data);
        }
        self.media_bytes += data.len() as u64;
        self.clips.push(Clip { data, info });
        let index = self.clips.len() - 1;
        self.clip_index.insert(src.to_owned(), index);
        Some(index)
    }

    /// Finds the sound of a transition or an effect. PowerPoint takes only
    /// WAV files for these.
    pub(crate) fn short_sound(&mut self, src: &str, path: &str) -> Option<crate::motion::Sound> {
        let clip = self.load_clip(src, path, false)?;
        if self.clips[clip].info.kind != clip::Kind::Wav {
            self.error(
                path,
                "the sound of a transition or an effect is a WAV file; PowerPoint plays no other here",
                Some("convert it to WAV, or place it with {\"type\": \"audio\"}"),
            );
            return None;
        }
        // What PowerPoint shows in its list, without what leads to it.
        let name = if src.starts_with("data:") {
            "sound.wav"
        } else {
            src.rsplit(['/', '\\']).next().unwrap_or(src)
        };
        let name = name.chars().take(120).collect();
        Some(crate::motion::Sound { clip, name })
    }

    /// The proportions of a film, if it can be loaded. Problems are
    /// reported when it is placed.
    pub(crate) fn film_aspect(&mut self, e: &VideoEl) -> Option<f64> {
        let Some(src) = &e.src else {
            // Of a film on the web only its picture says how wide it is.
            let poster = e.poster.as_ref();
            return poster.and_then(|p| self.aspect(p)).or(Some(16.0 / 9.0));
        };
        let index = self.trial(|b| b.load_clip(src, "", true));
        let info = &self.clips.get(index?)?.info;
        (info.width > 0).then(|| f64::from(info.width) / f64::from(info.height.max(1)))
    }

    /// Reads a number of seconds.
    fn second(&mut self, value: Option<f64>, key: &str, path: &str) -> Option<u32> {
        let value = value?;
        if (0.0..=86_400.0).contains(&value) {
            return Some((value * 1000.0).round() as u32);
        }
        self.error(
            &format!("{path}/{key}"),
            "this is a number of seconds, from 0 to a day",
            None,
        );
        None
    }

    /// Puts together how a clip plays.
    fn play_of(&mut self, clip: usize, p: &Playing, path: &str) -> Play {
        let info = self.clips[clip].info.clone();
        let odd: Vec<&str> = info
            .codecs
            .iter()
            .map(String::as_str)
            .filter(|c| !plays_everywhere(c))
            .collect();
        if !odd.is_empty() {
            self.warn(
                &format!("{path}/src"),
                format!(
                    "the file is encoded as \"{}\", which some computers do not play",
                    odd.join("\", \"")
                ),
                Some(if info.kind.is_video() {
                    "H.264 with AAC sound in an MP4 file plays everywhere"
                } else {
                    "MP3, or AAC in an M4A file, plays everywhere"
                }),
            );
        }
        let volume = match p.volume {
            Some(v) if (0.0..=100.0).contains(&v) => v,
            Some(_) => {
                self.error(
                    &format!("{path}/volume"),
                    "the volume goes from 0 to 100",
                    None,
                );
                80.0
            }
            None => 80.0,
        };
        let from = self.second(p.from, "from", path).unwrap_or(0);
        let to = self.second(p.to, "to", path);
        let mut trim = [from, 0];
        let mut millis = info.millis;
        match info.millis {
            Some(all) => {
                // The file may be a little shorter than its name says.
                let end = match to {
                    Some(t) if t > all.saturating_add(500) => {
                        self.warn(
                            &format!("{path}/to"),
                            format!(
                                "the file plays for {:.1} seconds only",
                                f64::from(all) / 1000.0
                            ),
                            None,
                        );
                        all
                    }
                    Some(t) => t.min(all),
                    None => all,
                };
                if from >= end {
                    self.error(
                        &format!("{path}/{}", if p.from.is_some() { "from" } else { "to" }),
                        format!(
                            "nothing is left to play: from {:.1} to {:.1} seconds",
                            f64::from(from) / 1000.0,
                            f64::from(end) / 1000.0
                        ),
                        None,
                    );
                    trim = [0, 0];
                } else {
                    trim[1] = all - end;
                    millis = Some(end - from);
                }
            }
            None if to.is_some() => self.error(
                &format!("{path}/to"),
                "the file does not say how long it plays, so its end cannot be cut off",
                None,
            ),
            None => {}
        }
        let fade = [
            self.second(p.fade_in, "fade_in", path).unwrap_or(0),
            self.second(p.fade_out, "fade_out", path).unwrap_or(0),
        ];
        if millis.is_some_and(|m| fade[0].saturating_add(fade[1]) > m) {
            self.error(
                &format!(
                    "{path}/{}",
                    if p.fade_in.is_some() {
                        "fade_in"
                    } else {
                        "fade_out"
                    }
                ),
                "fading in and out takes longer than the clip plays",
                None,
            );
        }
        Play {
            source: Source::File(clip),
            video: info.kind.is_video(),
            volume: (volume * 1000.0).round() as u32,
            muted: false,
            looped: p.again.0,
            rewind: p.rewind,
            trim,
            fade,
            millis,
            full_screen: false,
            slides: 1,
            started: p.start != ClipStart::Press,
            hidden: false,
            tracks: Vec::new(),
            heard: info.codecs.iter().any(|c| is_sound(c)),
        }
    }

    /// Checks the bookmarks of a clip that plays for `millis` in all.
    fn bookmarks(&mut self, p: &Playing, millis: Option<u32>, path: &str) -> Vec<(String, u32)> {
        let mut out: Vec<(String, u32)> = Vec::new();
        let path = format!("{path}/bookmarks");
        if p.bookmarks.len() > MAX_BOOKMARKS {
            let message = format!("a clip has at most {MAX_BOOKMARKS} bookmarks");
            self.error(&path, message, None);
            return out;
        }
        for (i, mark) in p.bookmarks.iter().enumerate() {
            let at = format!("{path}/{i}");
            let name = mark.name.trim();
            if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
                self.error(
                    &format!("{at}/name"),
                    "the name of a bookmark has 1 to 100 characters",
                    None,
                );
                continue;
            }
            if out.iter().any(|(n, _)| n == name) {
                self.error(
                    &format!("{at}/name"),
                    "another bookmark has this name already",
                    None,
                );
                continue;
            }
            let Some(when) = self.second(Some(mark.at), "at", &at) else {
                continue;
            };
            let late = millis.is_some_and(|m| when > m);
            let cut = p.from.is_some_and(|f| mark.at < f) || p.to.is_some_and(|t| mark.at > t);
            if late {
                self.error(
                    &format!("{at}/at"),
                    "the clip is over before this bookmark",
                    None,
                );
                continue;
            }
            if cut {
                self.warn(
                    &format!("{at}/at"),
                    "the bookmark lies in a part that is not played",
                    Some("it counts from the beginning of the file, as \"from\" and \"to\" do"),
                );
            }
            out.push((name.to_owned(), when));
        }
        // PowerPoint lists them in the order they are reached.
        out.sort_by_key(|(_, when)| *when);
        out
    }

    /// How a film on the web plays: PowerPoint leaves almost all of it to
    /// the place it comes from.
    fn web_play(&mut self, web: &str, e: &VideoEl, path: &str) -> Option<Play> {
        let Some(mut address) = web_film(web) else {
            self.error(
                &format!("{path}/web"),
                "a film is played from YouTube, Vimeo or TED, by an https address that names one film",
                Some("for any other address place a \"picture\" with a \"link\", or hand the film over and name it as \"src\""),
            );
            return None;
        };
        let p = &e.playing;
        let tube = address.contains("youtube");
        let unused = [
            ("volume", p.volume.is_some()),
            ("from", p.from.is_some() && !tube),
            ("to", p.to.is_some() && !tube),
            ("fade_in", p.fade_in.is_some()),
            ("fade_out", p.fade_out.is_some()),
            ("loop", p.again.0),
            ("rewind", p.rewind),
            ("bookmarks", !p.bookmarks.is_empty()),
            ("subtitles", !e.subtitles.is_empty()),
            ("muted", e.muted),
            ("full_screen", e.full_screen),
        ];
        for (key, _) in unused.iter().filter(|u| u.1) {
            self.warn(
                &format!("{path}/{key}"),
                format!("\"{key}\" is not used by a film on the web"),
                Some("hand the film over as a file and name it as \"src\""),
            );
        }
        let mut begins = None;
        for (key, name, value) in [("from", "start", p.from), ("to", "end", p.to)] {
            if let Some(ms) = self.second(value.filter(|_| tube), key, path) {
                // The place knows whole seconds only.
                let ms = (ms.saturating_add(500) / 1000).saturating_mul(1000);
                if key == "to" && begins.unwrap_or(0) >= ms {
                    self.error(
                        &format!("{path}/to"),
                        "the film ends before it begins",
                        Some("\"to\" has to be after \"from\", by a second at least"),
                    );
                    return None;
                }
                begins = Some(ms);
                // What the address itself says gives way.
                let own = format!("&{name}=");
                if let Some(i) = address.find(&own) {
                    let digits = address[i + own.len()..].bytes();
                    let n = digits.take_while(u8::is_ascii_digit).count();
                    address.replace_range(i..i + own.len() + n, "");
                }
                address.push_str(&format!("{own}{}", (f64::from(ms) / 1000.0).round()));
            }
        }
        Some(Play {
            source: Source::Web(address),
            video: true,
            volume: 80_000,
            muted: false,
            looped: false,
            rewind: false,
            trim: [0, 0],
            fade: [0, 0],
            millis: None,
            full_screen: false,
            slides: 1,
            started: p.start != ClipStart::Press,
            hidden: false,
            tracks: Vec::new(),
            heard: false,
        })
    }

    /// Reads the subtitles of a film that plays for `millis`.
    fn tracks(&mut self, list: &[Subtitle], millis: Option<u32>, path: &str) -> Vec<Track> {
        let mut out: Vec<Track> = Vec::new();
        if list.len() > MAX_TRACKS {
            self.error(
                &format!("{path}/subtitles"),
                format!("a film has subtitles in at most {MAX_TRACKS} languages"),
                None,
            );
            return out;
        }
        for (i, subtitle) in list.iter().enumerate() {
            let at = format!("{path}/subtitles/{i}");
            let lang = match &subtitle.lang {
                Some(lang) if is_lang(lang) => lang.clone(),
                Some(_) => {
                    self.error(
                        &format!("{at}/lang"),
                        "this is no language",
                        Some("write it as \"de\" or \"en-GB\""),
                    );
                    continue;
                }
                None => match &self.lang {
                    Some(lang) => lang.clone(),
                    None => {
                        self.error(
                            &at,
                            "nothing says in which language the subtitles are",
                            Some("add \"lang\", such as \"de\""),
                        );
                        continue;
                    }
                },
            };
            if out.iter().any(|t| t.lang.eq_ignore_ascii_case(&lang)) {
                self.error(
                    &format!("{at}/lang"),
                    format!("the film already has subtitles in \"{lang}\""),
                    Some("give each its own \"lang\""),
                );
                continue;
            }
            let src = format!("{at}/src");
            let Some(data) = self.bytes(
                &subtitle.src,
                &src,
                MAX_BYTES as u64,
                "a file of subtitles",
                "data:text/vtt",
            ) else {
                continue;
            };
            let read = match Subtitles::read(&data) {
                Ok(read) => read,
                Err(e) => {
                    self.error(&src, e.to_string(), None);
                    continue;
                }
            };
            if millis.is_some_and(|m| read.last_start() >= u64::from(m)) {
                self.warn(
                    &src,
                    format!(
                        "the last of the subtitles begins at {:.1} seconds, after the film is over",
                        read.last_start() as f64 / 1000.0
                    ),
                    Some("see whether they belong to this film"),
                );
            }
            if read.styled {
                self.warn(
                    &src,
                    "the subtitles bring their own colours or regions, which are left out",
                    None,
                );
            }
            let data = read.to_vtt().into_bytes();
            if self.make_room(data.len(), &src).is_none() {
                return out;
            }
            self.media_bytes += data.len() as u64;
            out.push(Track {
                data,
                label: own_name(&lang),
                lang,
            });
        }
        out
    }

    fn not_in_a_group(&mut self, path: &str) -> bool {
        if self.group_depth > 0 {
            self.error(
                path,
                "sound and video cannot lie in a group",
                Some("place them beside the group"),
            );
        }
        self.group_depth == 0
    }

    /// Places a film.
    pub(crate) fn video(&mut self, e: &VideoEl, frame: Rect, path: &str, out: &mut Vec<Shape>) {
        if !self.not_in_a_group(path) {
            return;
        }
        let (mut play, marks, size) = match (&e.src, &e.web) {
            (Some(src), None) => {
                let at = format!("{path}/src");
                let Some(index) = self.load_clip(src, &at, true) else {
                    return;
                };
                let info = self.clips[index].info.clone();
                if !info.kind.is_video() {
                    self.error(
                        &at,
                        "the file holds sound only",
                        Some("use {\"type\": \"audio\"}"),
                    );
                    return;
                }
                let mut play = self.play_of(index, &e.playing, path);
                play.muted = e.muted;
                play.heard &= !e.muted && play.volume > 0;
                play.full_screen = e.full_screen;
                play.tracks = self.tracks(&e.subtitles, info.millis, path);
                let marks = self.bookmarks(&e.playing, info.millis, path);
                (play, marks, Some((info.width, info.height)))
            }
            (None, Some(web)) => match self.web_play(web, e, path) {
                Some(play) => (play, Vec::new(), None),
                None => return,
            },
            (Some(_), Some(_)) => {
                self.error(
                    &format!("{path}/web"),
                    "a film has either a \"src\" or a \"web\" address",
                    None,
                );
                return;
            }
            (None, None) => {
                self.error(
                    path,
                    "\"src\" is missing",
                    Some("name a file that was handed over, or give the address of a film on YouTube, Vimeo or TED as \"web\""),
                );
                return;
            }
        };
        let (width, height) = size.unwrap_or((1920, 1080));
        let mut aspect = f64::from(width) / f64::from(height.max(1));
        let poster = match &e.poster {
            Some(src) => {
                let at = format!("{path}/poster");
                let Some(i) = self.load(src, &at) else { return };
                let p = self.media[i].info;
                if p.format == image::Format::Svg {
                    self.error(
                        &at,
                        "the picture of a film cannot be an SVG",
                        Some("use a PNG or JPEG"),
                    );
                    return;
                }
                let other = f64::from(p.width) / f64::from(p.height);
                if size.is_none() {
                    aspect = other;
                } else if (other / aspect - 1.0).abs() > 0.03 {
                    self.warn(
                        &at,
                        format!(
                            "the picture has other proportions than the film ({width}x{height}) and will be distorted"
                        ),
                        None,
                    );
                }
                i
            }
            None => {
                let (w, h) = clip::fitted(width, height, POSTER_SIDE);
                let key = format!("film {w}x{h}");
                // Dark in every design, with a touch of its own colour.
                let accent = self.design.rgb(&Color::scheme(SchemeColor::Accent(1)));
                let dark = mix([18, 20, 26], accent, 0.14);
                let drawn = self.drawn(&key, path, || film_picture(w, h, dark, [255; 3]));
                let Some(i) = drawn else { return };
                i
            }
        };
        play.video = true;
        let picture = Picture {
            src: e.src.clone().unwrap_or_default(),
            fallback: None,
            alt: e.alt.clone(),
            fit: e.fit,
            mask: e.mask,
            opacity: None,
            stroke: e.stroke.clone(),
            caption: e.caption.clone(),
            place: e.place.clone(),
            finish: e.finish.clone(),
        };
        let before = out.len();
        self.picture_of(
            &picture,
            poster,
            Some((play, aspect)),
            frame,
            path,
            None,
            out,
        );
        name_marks(&mut out[before..], marks);
    }

    /// The side of the sign a sound has when nothing limits it.
    pub(crate) fn sound_side(&self, e: &AudioEl) -> f64 {
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let w = e.place.width.map(|d| d.resolve(sw));
        let h = e.place.height.map(|d| d.resolve(sh));
        match (w, h) {
            (Some(w), Some(h)) => w.min(h),
            (Some(side), None) | (None, Some(side)) => side,
            (None, None) => 48.0 * self.scale(),
        }
        .max(1.0)
    }

    /// Places a sound: a loudspeaker to click on, or nothing to be seen.
    pub(crate) fn audio(
        &mut self,
        e: &AudioEl,
        room: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let at = format!("{path}/src");
        let Some(index) = self
            .not_in_a_group(path)
            .then(|| self.load_clip(&e.src, &at, false))
            .flatten()
        else {
            return;
        };
        if self.clips[index].info.kind.is_video() {
            self.error(
                &at,
                "the file holds a film",
                Some("use {\"type\": \"video\"}"),
            );
            return;
        }
        let marks = self.bookmarks(&e.playing, self.clips[index].info.millis, path);
        let mut play = self.play_of(index, &e.playing, path);
        play.slides = match e.slides {
            Some(Slides::All) => ALL_SLIDES,
            Some(Slides::Number(n)) => n,
            None => 1,
        };
        play.hidden = e.hidden;
        if e.hidden && !play.started {
            self.warn(
                &format!("{path}/hidden"),
                "nobody can start a sound that is not to be seen",
                Some("add \"start\": \"after\" to let it start by itself"),
            );
        }
        if e.hidden
            && (e.place.is_explicit()
                || e.place.width.is_some()
                || e.place.height.is_some()
                || e.align.is_some()
                || e.color.is_some())
        {
            self.warn(
                &format!("{path}/hidden"),
                "the sign of a hidden sound is not to be seen, so its place, size and colour are not used",
                None,
            );
        }
        let ground = e
            .color
            .map_or_else(|| self.accent_on(ink), |Paint(color)| color);
        let mark = self.ink_on(&ground);
        let slide = self.design.slot(SchemeColor::Bg1);
        let (ground, mark) = (self.design.rgb_over(&ground, slide), self.design.rgb(&mark));
        let [r, g, b] = ground;
        let key = format!("sound {r:02x}{g:02x}{b:02x}");
        let Some(sign) = self.drawn(&key, path, || sound_picture(ground, mark)) else {
            return;
        };
        let grid = e.place.area.is_some() && e.place.width.is_none() && e.place.height.is_none();
        let frame = if e.hidden {
            // Above the slide: in the file, but not in the picture.
            let side = self.sound_side(e);
            Rect::new(0.0, -side - 12.0 * self.scale(), side, side)
        } else {
            let most = room.w.min(room.h);
            let side = if grid {
                most
            } else {
                self.sound_side(e).min(most)
            };
            let x = match e.align {
                Some(Align::Center) => room.x + (room.w - side) / 2.0,
                Some(Align::Right) => room.right() - side,
                _ => room.x,
            };
            Rect::new(x, room.y + (room.h - side) / 2.0, side, side)
        };
        let picture = Picture {
            src: e.src.clone(),
            alt: e.alt.clone(),
            mask: Mask::Circle,
            place: e.place.clone(),
            finish: e.finish.clone(),
            ..Picture::default()
        };
        let before = out.len();
        self.picture_of(&picture, sign, Some((play, 1.0)), frame, path, None, out);
        name_marks(&mut out[before..], marks);
        if e.hidden {
            for shape in &mut out[before..] {
                shape.unseen = true;
            }
        }
    }

    /// Lets the slide start a clip: an entry among the effects, after those
    /// the element itself has.
    pub(crate) fn start_clip(&mut self, start: ClipStart, shapes: &mut [Shape]) {
        let start = match start {
            ClipStart::Press => return,
            ClipStart::Click => Start::Click,
            ClipStart::With => Start::With,
            ClipStart::After => Start::After,
        };
        let Some(shape) = shapes.iter_mut().find(|s| s.play().is_some()) else {
            return;
        };
        self.effect_seq += 1;
        let order = shape.effects.iter().map(|e| e.order).max().unwrap_or(0);
        let duration = crate::motion::plays_for(shape);
        shape.effects.push(Effect {
            play: true,
            start,
            duration,
            order,
            seq: self.effect_seq,
            ..Effect::none()
        });
    }
}

/// Gives the shape that plays its bookmarks.
fn name_marks(shapes: &mut [Shape], marks: Vec<(String, u32)>) {
    if let Some(shape) = shapes.iter_mut().find(|s| s.play().is_some()) {
        shape.clip = Some(marks);
    }
}

impl Shape {
    /// How the shape plays, if it is a sound or a film.
    pub fn play(&self) -> Option<&Play> {
        match &self.kind {
            ShapeKind::Picture(p) => p.play.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_show_what_they_stand_for() {
        let limits = kheru_ooxml::Limits::default();
        let film = film_picture(1920, 1080, [10, 10, 10], [250, 250, 250]);
        let info = image::sniff(&film, 4096, &limits).unwrap();
        assert_eq!((info.width, info.height), (960, 540));
        let sound = sound_picture([0, 0, 200], [255, 255, 255]);
        assert!(image::sniff(&sound, 4096, &limits).is_ok());
        assert!(film.len() < 40_000 && sound.len() < 20_000);
    }

    #[test]
    fn inside_is_positive_within() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!((inside(&square, 5.0, 2.0) - 2.0).abs() < 1.0e-9);
        assert!(inside(&square, 12.0, 5.0) < 0.0);
    }
}
