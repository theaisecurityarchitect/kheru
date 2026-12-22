//! Finds Markdown in texts. Kheru does not read it: `**bold**` stands on the
//! slide with its stars. Whoever writes that means bold letters, so it is
//! said where it stands and what to write instead.
//!
//! Better one sign too few is found than one too many: stars and hashes also
//! mark footnotes, multiply numbers and count things.

use crate::model::{Inline, Span};

/// How much of one text is looked at, in bytes.
const LOOKED_AT: usize = 20_000;
/// How often the end of a pair is looked for.
const TRIES: usize = 40;

/// A sign of Markdown as it is told, and what to write instead.
pub(crate) type Sign = (&'static str, &'static str);

const PAIRS: &[(&str, &str)] = &[
    (
        "***",
        "write bold text as a piece of a list: [\"Sales \", {\"type\": \"strong\", \"text\": \"doubled\"}]",
    ),
    (
        "**",
        "write bold text as a piece of a list: [\"Sales \", {\"type\": \"strong\", \"text\": \"doubled\"}]",
    ),
    (
        "__",
        "write bold text as a piece of a list: [\"Sales \", {\"type\": \"strong\", \"text\": \"doubled\"}]",
    ),
    (
        "~~",
        "write struck text as a piece of a list: [\"Price \", {\"type\": \"strike\", \"text\": \"100\"}]",
    ),
    (
        "`",
        "write code as a piece of a list: [\"Call \", {\"type\": \"code\", \"text\": \"run()\"}]",
    ),
    (
        "*",
        "write italic text as a piece of a list: [\"The \", {\"type\": \"emph\", \"text\": \"new\"}, \" plant\"]",
    ),
    (
        "_",
        "write italic text as a piece of a list: [\"The \", {\"type\": \"emph\", \"text\": \"new\"}, \" plant\"]",
    ),
];
const LINK: &str = "write a link as a piece of a list: [\"See \", {\"type\": \"link\", \"to\": \"https://example.org\", \"text\": \"the report\"}]";
const HEADING: &str =
    "write a heading as an element of its own: {\"type\": \"heading\", \"text\": \"Results\"}";
const LIST: &str =
    "write a list as \"bullets\", or as {\"type\": \"list\", \"items\": [\"One\", \"Two\"]}";

/// The first sign of Markdown in a line of text; program code is left alone.
pub(crate) fn of_inline(inline: &Inline) -> Option<Sign> {
    inline.0.iter().find_map(|span| match span {
        Span::Text(t) => of(t),
        Span::Styled(s) if s.kind != "code" => of_inline(&s.text),
        Span::Link(l) => of_inline(&l.text),
        _ => None,
    })
}

/// The first sign of Markdown in a text.
pub(crate) fn of(text: &str) -> Option<Sign> {
    if !text.contains(['*', '_', '~', '`', '[', '#', '-']) {
        return None;
    }
    let mut end = text.len().min(LOOKED_AT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    let mut points = 0;
    for line in text.lines() {
        let start = line.trim_start();
        let after = start.trim_start_matches('#');
        let hashes = start.len() - after.len();
        // One alone is a number sign.
        if (2..=6).contains(&hashes) && after.starts_with(' ') && !after.trim().is_empty() {
            return Some(("##", HEADING));
        }
        // "- 5 %" is a number below zero.
        let point = ["- ", "* "].iter().find_map(|p| start.strip_prefix(p));
        points += usize::from(
            point.is_some_and(|p| !p.trim_start().starts_with(|c: char| c.is_ascii_digit())),
        );
        if points > 1 {
            return Some(("- ", LIST));
        }
        if let Some((sign, hint)) = PAIRS.iter().find(|(sign, _)| pair(line, sign)) {
            return Some((sign, hint));
        }
        if link(line) {
            return Some(("[...](...)", LINK));
        }
    }
    None
}

/// Whether a piece of a line stands between two of these signs as Markdown
/// has it: they touch the piece inside, and no word outside.
fn pair(line: &str, sign: &str) -> bool {
    let mark = sign.chars().next().unwrap_or(' ');
    let outside = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != mark);
    // A star behind a word, a bracket or an amount leads to a footnote.
    let begins =
        |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || "([{\"'„“”‚‘’»«›‹:–—/".contains(c));
    let starts = |c: char| {
        c.is_alphanumeric()
            || "([{\"'„“‚‘»«›‹".contains(c)
            || sign != "*" && !")]},.;:!?".contains(c)
    };
    let inside = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && c != mark);
    let mut open: Option<usize> = None;
    for (at, _) in line.match_indices(sign).take(TRIES) {
        let (before, after) = (
            line[..at].chars().next_back(),
            line[at + sign.len()..].chars().next(),
        );
        if let Some(from) = open
            && inside(before)
            && outside(after)
        {
            let held = &line[from..at];
            // `__init__` is a name.
            if held.chars().any(char::is_alphanumeric) && (mark != '_' || held.contains(' ')) {
                return true;
            }
        }
        if begins(before) && inside(after) && after.is_some_and(starts) {
            open = Some(at + sign.len());
        }
    }
    false
}

/// Whether a line holds `[text](address)`.
fn link(line: &str) -> bool {
    line.match_indices("](").take(TRIES).any(|(at, _)| {
        let to = &line[at + 2..];
        let Some(end) = to.find(')') else {
            return false;
        };
        let to = &to[..end];
        line[..at].contains('[')
            && !to.contains(char::is_whitespace)
            && (["http://", "https://", "mailto:", "#", "/", "./", "www."]
                .iter()
                .any(|s| to.starts_with(s))
                || [".md", ".html", ".htm", ".pdf"]
                    .iter()
                    .any(|s| to.ends_with(s)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_of_markdown_are_found() {
        for (text, sign) in [
            ("**Fett** hier", "**"),
            ("Das ist (**sehr wichtig**).", "**"),
            ("Umsatz: **+12 %**", "**"),
            ("__sehr wichtig__", "__"),
            ("ein *neues* Werk", "*"),
            ("nur ~~100~~ 80 Euro", "~~"),
            ("Aufruf von `run()` genügt", "`"),
            ("siehe [Bericht](https://example.org/a)", "[...](...)"),
            ("## Ergebnisse", "##"),
            ("***wichtig***", "***"),
            ("_kursiv gesetzt_ und mehr", "_"),
            ("siehe [Seite](docs/a.md)", "[...](...)"),
            ("Punkte:\n- eins\n- zwei", "- "),
        ] {
            assert_eq!(of(text).map(|s| s.0), Some(sign), "{text}");
        }
    }

    #[test]
    fn other_uses_of_the_signs_are_left_alone() {
        for text in [
            "Umsatz* und Gewinn*",
            "* vorläufig",
            "** vorläufig, *** geschätzt",
            "2 * 3 * 4",
            "2*3*4 und 2**3**4",
            "Kolleg*innen und Kund*innen",
            "# of users",
            "#1 in Europe",
            "__init__ und snake_case_name",
            "- 12 %",
            "- 5 %\n- 7 %",
            "Umsatz (netto)*, Gewinn (brutto)*",
            "„Umsatz“*, „Gewinn“*",
            "Preis: 5 €*, 7 €*",
            "Felder mit (*) sind Pflicht (*)",
            "(*) optional (**) required (*) (**)",
            "*.txt/*.csv",
            "SELECT *, count(*) FROM t",
            "_id und user_name",
            "[1] (siehe Anhang)",
            "a[i](x)",
            "5 ` und 6 ´",
            "~~",
            "****",
            "-",
            "`",
            "",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
    }

    #[test]
    fn a_long_text_ends_soon() {
        let text = "**a ".repeat(500_000);
        let begun = std::time::Instant::now();
        assert_eq!(of(&text), None);
        assert!(begun.elapsed().as_secs() < 2);
    }
}
