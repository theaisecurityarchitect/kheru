//! Subtitles of films: reading WebVTT and SubRip, and writing WebVTT that
//! holds nothing but what is shown.
//!
//! Comments, names of cues, style sheets and regions are not kept: the first
//! two are not shown to anybody, and the others are no text.

use crate::error::{Error, Result};

/// The largest file of subtitles that is read, in bytes. A film of three
/// hours has about a tenth of it.
pub const MAX_BYTES: usize = 2 << 20;

/// The deepest tags within each other in one subtitle.
const MAX_NESTED: usize = 16;

/// One text and when it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cue {
    start: u64,
    end: u64,
    /// Where it stands, as WebVTT writes it, each with a space before it.
    settings: String,
    /// The text, as WebVTT writes it.
    text: String,
}

/// Subtitles in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtitles {
    cues: Vec<Cue>,
    /// Whether the file had a style sheet or regions, which are left out.
    pub styled: bool,
}

fn bad(line: usize, what: &str) -> Error {
    Error::Invalid(format!("line {line}: {what}"))
}

/// Reads a time such as `01:02.500`, `1:00:02,500`, in thousandths of a
/// second.
fn time(text: &str) -> Option<u64> {
    let number = |s: &str, most: usize| -> Option<u64> {
        ((1..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let (whole, part) = text.split_once(['.', ','])?;
    if part.len() != 3 {
        return None;
    }
    let mut fields = whole.rsplit(':');
    let seconds = number(fields.next()?, 2)?;
    let minutes = number(fields.next()?, 2)?;
    let hours = fields.next().map_or(Some(0), |h| number(h, 4))?;
    (fields.next().is_none() && seconds < 60 && minutes < 60)
        .then_some(((hours * 60 + minutes) * 60 + seconds) * 1000 + number(part, 3)?)
}

fn write_time(out: &mut String, millis: u64) {
    let seconds = millis / 1000;
    out.push_str(&format!(
        "{:02}:{:02}:{:02}.{:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        millis % 1000
    ));
}

/// Whether a line says when a text is shown.
fn is_timing(line: &str) -> bool {
    line.split_once("-->").is_some_and(|(from, to)| {
        time(from.trim()).is_some()
            && to
                .split_whitespace()
                .next()
                .is_some_and(|t| time(t).is_some())
    })
}

/// A text of SubRip without the codes some programs leave in it, such as
/// `{\an8}` for the place.
fn without_codes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Line by line: what is not closed in one is left as it is.
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut rest = line;
        while let Some(at) = rest.find("{\\") {
            let Some(end) = rest[at..].find('}') else {
                break;
            };
            out.push_str(&rest[..at]);
            rest = &rest[at + end + 1..];
        }
        out.push_str(rest);
    }
    out
}

/// The settings of a cue that are known and say where it stands.
fn settings(text: &str) -> String {
    let mut out = String::new();
    let mut seen: Vec<&str> = Vec::new();
    let numbers = |s: &str| {
        let s = s.strip_prefix('-').unwrap_or(s);
        let s = s.strip_suffix('%').unwrap_or(s);
        (1..=8).contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && s.bytes().filter(|b| *b == b'.').count() <= 1
            && s.bytes().any(|b| b.is_ascii_digit())
    };
    for setting in text.split_whitespace() {
        let Some((name, value)) = setting.split_once(':') else {
            continue;
        };
        let (main, side) = value.split_once(',').unwrap_or((value, "start"));
        let ok = match name {
            "vertical" => matches!(value, "rl" | "lr"),
            "align" => matches!(value, "start" | "center" | "end" | "left" | "right"),
            "line" => numbers(main) && matches!(side, "start" | "center" | "end"),
            "position" => {
                main.ends_with('%')
                    && !main.starts_with('-')
                    && numbers(main)
                    && matches!(side, "start" | "line-left" | "center" | "line-right")
            }
            "size" => value.ends_with('%') && !value.starts_with('-') && numbers(value),
            _ => false,
        };
        if ok && !seen.contains(&name) {
            seen.push(name);
            out.push(' ');
            // Without a side the default stays the default.
            out.push_str(setting);
        }
    }
    out
}

/// The name of a tag that is kept.
fn known(name: &str) -> bool {
    matches!(name, "b" | "i" | "u" | "c" | "v" | "lang" | "ruby" | "rt")
}

/// Adds plain text, in which `&lt;` and the like may stand already.
fn add_text(out: &mut String, text: &str) {
    const NAMES: [&str; 6] = ["&amp;", "&lt;", "&gt;", "&lrm;", "&rlm;", "&nbsp;"];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '&'
            && let Some(name) = NAMES.iter().find(|n| rest.starts_with(**n))
        {
            out.push_str(name);
            rest = &rest[name.len()..];
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
}

/// The text of a cue with the tags that are known, each of them closed.
/// Others, as the fonts of SubRip, are left out; what is no tag is text.
fn cue_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        add_text(&mut out, &rest[..at]);
        rest = &rest[at..];
        let inner_end = rest[1..].find(['<', '>']).map(|e| e + 1);
        let Some(end) = inner_end.filter(|e| rest.as_bytes()[*e] == b'>') else {
            // No end: a sign for "less than".
            out.push_str("&lt;");
            rest = &rest[1..];
            continue;
        };
        let inner = &rest[1..end];
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim();
            if open.last() == Some(&name) {
                open.pop();
                out.push_str(&format!("</{name}>"));
            }
        } else if inner.starts_with(|c: char| c.is_ascii_digit()) && time(inner).is_some() {
            out.push_str(&format!("<{inner}>"));
        } else if inner.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let (head, note) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            let mut parts = head.split('.');
            let name = parts.next().unwrap_or("");
            if known(name) && open.len() < MAX_NESTED {
                out.push('<');
                out.push_str(name);
                for class in parts.filter(|c| {
                    !c.is_empty()
                        // With the end of the tag that would be an arrow.
                        && !c.ends_with('-')
                        && c.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                }) {
                    out.push('.');
                    out.push_str(class);
                }
                // First what is not seen goes: dashes could hide behind it.
                let note: String = note
                    .chars()
                    .map(|c| if matches!(c, '\n' | '\t') { ' ' } else { c })
                    .filter(|c| !c.is_control())
                    .collect();
                let note = note.trim_end_matches(|c: char| c == '-' || c.is_whitespace());
                let note = note.trim_start();
                if matches!(name, "v" | "lang") && !note.is_empty() {
                    out.push(' ');
                    add_text(&mut out, note);
                }
                out.push('>');
                open.push(name);
            }
        } else {
            out.push_str("&lt;");
            rest = &rest[1..];
            continue;
        }
        rest = &rest[end + 1..];
    }
    add_text(&mut out, rest);
    for name in open.iter().rev() {
        out.push_str(&format!("</{name}>"));
    }
    out
}

impl Subtitles {
    /// Reads WebVTT, or SubRip (`.srt`), which is told from the content.
    /// What is wrong is said with the number of the line.
    pub fn read(data: &[u8]) -> Result<Self> {
        if data.len() > MAX_BYTES {
            return Err(Error::Limit {
                what: "bytes of a file of subtitles",
                limit: MAX_BYTES as u64,
            });
        }
        let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
        let text = std::str::from_utf8(data)
            .ok()
            .filter(|t| !t.contains('\0'))
            .ok_or_else(|| Error::Invalid("subtitles have to be text in UTF-8".to_owned()))?;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = text
            .split('\n')
            .enumerate()
            .map(|(i, l)| (i + 1, l))
            .peekable();
        let vtt = text
            .strip_prefix("WEBVTT")
            .is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t', '\n']));
        if vtt {
            // The header goes on up to an empty line.
            while lines.next_if(|(_, l)| !l.is_empty()).is_some() {}
        }
        let mut out = Self {
            cues: Vec::new(),
            styled: false,
        };
        loop {
            while lines.next_if(|(_, l)| l.trim().is_empty()).is_some() {}
            let Some((number, first)) = lines.next() else {
                break;
            };
            let word = |w: &str| {
                first
                    .strip_prefix(w)
                    .is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t']))
            };
            let aside = vtt && !first.contains("-->") && {
                let style = out.cues.is_empty() && (word("STYLE") || word("REGION"));
                out.styled |= style;
                style || word("NOTE")
            };
            if aside {
                while lines.next_if(|(_, l)| !l.is_empty()).is_some() {}
                continue;
            }
            let (number, timing) = if first.contains("-->") {
                (number, first)
            } else {
                match lines.next_if(|(_, l)| l.contains("-->")) {
                    Some(next) => next,
                    None if out.cues.is_empty() && !vtt => {
                        return Err(Error::Invalid(
                            "these are no subtitles: the file neither begins with WEBVTT nor with a time such as 00:00:01,000 --> 00:00:04,000"
                                .to_owned(),
                        ));
                    }
                    None => {
                        return Err(bad(
                            number,
                            "a time such as 00:01.000 --> 00:04.000 has to stand before the text",
                        ));
                    }
                }
            };
            let (from, rest) = timing.split_once("-->").unwrap_or((timing, ""));
            let rest = rest.trim();
            let (to, more) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let (Some(start), Some(end)) = (time(from.trim()), time(to)) else {
                return Err(bad(
                    number,
                    "the times have to be written as 00:01.000 --> 00:04.000",
                ));
            };
            if end <= start {
                return Err(bad(number, "the text ends before it begins"));
            }
            let mut held = String::new();
            // The next one may follow without an empty line between.
            while let Some((_, line)) =
                lines.next_if(|(_, l)| !l.trim().is_empty() && !is_timing(l))
            {
                if !held.is_empty() {
                    held.push('\n');
                }
                held.push_str(line);
            }
            if !vtt {
                if lines.peek().is_some_and(|(_, l)| is_timing(l)) {
                    // The number of the next one stands before its time.
                    let cut = held.rfind('\n').map_or(0, |i| i + 1);
                    if held[cut..].trim().bytes().all(|b| b.is_ascii_digit()) {
                        held.truncate(cut);
                    }
                }
                held = without_codes(&held);
            }
            let text = cue_text(&held);
            // A line without words would end the text early.
            let text: Vec<&str> = text.split('\n').filter(|l| !l.trim().is_empty()).collect();
            if text.is_empty() {
                continue;
            }
            out.cues.push(Cue {
                start,
                end,
                settings: settings(more),
                text: text.join("\n"),
            });
        }
        if out.cues.is_empty() {
            return Err(Error::Invalid("the file holds no subtitles".to_owned()));
        }
        // WebVTT wants them in the order in which they begin.
        out.cues.sort_by_key(|c| c.start);
        Ok(out)
    }

    /// When the last text begins, in thousandths of a second.
    pub fn last_start(&self) -> u64 {
        self.cues.last().map_or(0, |c| c.start)
    }

    /// How many texts there are.
    pub fn count(&self) -> usize {
        self.cues.len()
    }

    /// The subtitles as WebVTT.
    pub fn to_vtt(&self) -> String {
        let mut out = String::from("WEBVTT\n");
        for cue in &self.cues {
            out.push('\n');
            write_time(&mut out, cue.start);
            out.push_str(" --> ");
            write_time(&mut out, cue.end);
            out.push_str(&cue.settings);
            out.push('\n');
            out.push_str(&cue.text);
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vtt(text: &str) -> String {
        Subtitles::read(text.as_bytes()).unwrap().to_vtt()
    }

    /// Found by a fuzzer.
    #[test]
    fn signs_that_are_not_seen_hide_no_arrow() {
        for name in ["Ann--\u{6}-", "Ann --\u{6}", "\u{6} Ann\u{6} \u{6}-"] {
            let got = vtt(&format!("WEBVTT\n\n00:01.000 --> 00:02.000\n<v {name}>Hi"));
            assert!(got.ends_with("\n<v Ann>Hi</v>\n"), "{got:?}");
            assert_eq!(vtt(&got), got);
        }
    }

    #[test]
    fn webvtt_keeps_what_is_shown() {
        let got = vtt(
            "\u{FEFF}WEBVTT - by Jane\r\nKind: captions\r\n\r\nNOTE written by\r\nJane\r\n\r\nSTYLE\r\n::cue { color: red }\r\n\r\nintro\r\n00:01.000 --> 00:02.500 align:start line:0 region:x foo:bar\r\n<v Anna>Hi &amp; <b>welcome</b>\r\n- all\r\n",
        );
        assert_eq!(
            got,
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.500 align:start line:0\n<v Anna>Hi &amp; <b>welcome</b>\n- all</v>\n"
        );
        // What was written is read as the same.
        assert_eq!(vtt(&got), got);
        assert!(
            Subtitles::read(b"WEBVTT\n\nSTYLE\nx\n\n00:01.000 --> 00:02.000\na")
                .unwrap()
                .styled
        );
    }

    #[test]
    fn subrip_is_read_as_well() {
        let got = vtt(
            "2\n00:00:05,000 --> 00:00:06,000\n<font color=\"red\">3 < 4 & 5 --> 6</font>\n\n1\n00:00:01,000 --> 00:00:02,000\n<i>One\n",
        );
        assert_eq!(
            got,
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n<i>One</i>\n\n00:00:05.000 --> 00:00:06.000\n3 &lt; 4 &amp; 5 --&gt; 6\n"
        );
    }

    #[test]
    fn no_arrow_is_left_in_a_text() {
        let got = vtt(
            "WEBVTT\n\n00:01.000 --> 00:02.000\n<c.x-->one\n<v Ann -->two\n00:03.000 --> 00:04.000\nthree",
        );
        assert_eq!(got.matches("-->").count(), 2, "{got}");
        assert!(got.contains("00:00:03.000 --> 00:00:04.000\nthree"));
        assert!(got.contains("<c>one\n<v Ann>two"), "{got}");
        let got = vtt(
            "1\n00:00:01,000 --> 00:00:02,000\n{\\an8}One {\\x\n2\n00:00:03,000 --> 00:00:04,000\nTwo",
        );
        assert!(got.contains("02.000\nOne {\\x\n\n00:00:03"), "{got}");
    }

    #[test]
    fn codes_that_do_not_end_cost_little() {
        let start = std::time::Instant::now();
        for code in ["{\\", "{\\}", "{\\\n"] {
            let text = code.repeat(300_000);
            vtt(&format!("1\n00:00:01,000 --> 00:00:02,000\nA{text}"));
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn what_is_wrong_is_said_with_its_line() {
        let wrong = |t: &[u8]| Subtitles::read(t).unwrap_err().to_string();
        assert!(wrong(b"WEBVTT\n\n00:01 --> 00:02\nx").starts_with("line 3: the times"));
        assert!(wrong(b"WEBVTT\n\n00:03.000 --> 00:02.000\nx").contains("line 3: the text ends"));
        assert!(wrong(b"WEBVTT\n\nHello\nyou").starts_with("line 3: a time"));
        assert!(wrong(b"WEBVTT\n").contains("no subtitles"));
        assert!(wrong(b"Hello").contains("neither begins"));
        assert!(wrong(b"\xFF\xFEW\0").contains("UTF-8"));
        assert!(wrong(b"WEBVTT\n\n00:00.000 --> 99999:00:02.000\nx").contains("times"));
        assert!(wrong(&vec![b'a'; MAX_BYTES + 1]).contains("limit"));
    }

    #[test]
    fn hostile_text_takes_little_time_and_stays_text() {
        let start = std::time::Instant::now();
        for piece in ["<", "<b>", "</b>", "<b", "&", "<1", "<v a>\n", "<script>"] {
            let mut text = String::from("WEBVTT\n\n00:01.000 --> 00:02.000\nx");
            text.push_str(&piece.repeat(400_000 / piece.len()));
            let got = vtt(&text);
            assert!(!got.contains("script"), "{piece}");
            assert_eq!(vtt(&got), got, "{piece}");
        }
        assert!(start.elapsed().as_secs() < 20);
    }
}
