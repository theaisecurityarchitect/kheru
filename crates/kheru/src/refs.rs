//! Numbers of formulas that are counted, and references to them.
//!
//! Both are settled before the document is read: a formula gets its number
//! written out, and a reference finds its target among the names collected
//! here, wherever it stands.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use serde_json::{Map, Value};

use crate::decode::{Cx, object};
use crate::model::{Inline, Link, Span, Styled, TextStyle};

object! {
    /// A reference to a formula with a `label`, as "Equation 1".
    pub struct RefEl {
        /// The `label` of the formula.
        pub to: String,
        /// The word before the number instead of "Equation" in the language
        /// of the presentation; an empty text leaves it out.
        pub supplement: Option<String>,
    }
    flatten(style: TextStyle)
    required(to)
}

/// The most characters of a number and of a name.
const LONGEST: usize = 64;

/// The deepest place that is looked into; nothing is read beyond it.
const DEPTH: usize = 200;

/// What a reference leads to.
#[derive(Debug, Clone, Default)]
struct Target {
    /// The number as it stands at the formula; empty without one.
    number: String,
    /// The slide, if its place is known.
    slide: Option<usize>,
}

/// The names of the formulas, and how a reference to one is called.
#[derive(Debug, Clone, Default)]
pub struct Labels {
    names: BTreeMap<String, Target>,
    lang: String,
}

/// A number in letters: a to z, then aa.
fn letters(mut n: usize) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(char::from(b'a' + (n % 26) as u8));
        n /= 26;
    }
    out.iter().rev().collect()
}

fn roman(n: usize) -> String {
    const SIGNS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if n >= 4000 {
        return n.to_string();
    }
    let mut left = n;
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while left >= value {
            out.push_str(sign);
            left -= value;
        }
    }
    out
}

/// Writes the `n`th number in a pattern: a 1 counts if there is no other
/// number, zeros before it say how many digits there are at least; a, A, i or
/// I counts if it is the only letter and there is no digit. Anything else is
/// a number the author chose.
fn counted(pattern: &str, n: usize) -> String {
    let digits = |c: char| c.is_ascii_digit();
    if let Some(start) = pattern.find(digits) {
        let rest = &pattern[start..];
        let run = &rest[..rest.find(|c| !digits(c)).unwrap_or(rest.len())];
        let after = &rest[run.len()..];
        if run.trim_start_matches('0') == "1" && !after.contains(digits) {
            let wide = run.len();
            return format!("{}{n:0wide$}{after}", &pattern[..start]);
        }
        return pattern.to_owned();
    }
    let mut signs = pattern.char_indices().filter(|(_, c)| c.is_alphabetic());
    if let (Some((at, sign)), None) = (signs.next(), signs.next()) {
        let text = match sign {
            'a' => letters(n),
            'A' => letters(n).to_uppercase(),
            'i' => roman(n),
            'I' => roman(n).to_uppercase(),
            _ => return pattern.to_owned(),
        };
        return format!("{}{text}{}", &pattern[..at], &pattern[at + 1..]);
    }
    pattern.to_owned()
}

/// What a formula is called in a language.
fn word(lang: &str) -> &'static str {
    let main = lang.split('-').next().unwrap_or("").to_ascii_lowercase();
    match main.as_str() {
        "bg" => "Уравнение",
        "ca" => "Equació",
        "cs" => "Rovnice",
        "da" => "Ligning",
        "de" => "Gleichung",
        "el" => "Εξίσωση",
        "es" => "Ecuación",
        "et" => "Võrrand",
        "fi" => "Yhtälö",
        "fr" => "Équation",
        "hr" => "Jednadžba",
        "hu" => "Egyenlet",
        "it" => "Equazione",
        "ja" | "zh" => "式",
        "ko" => "식",
        "nb" | "nn" | "no" => "Ligning",
        "nl" => "Vergelijking",
        "pl" => "Równanie",
        "pt" => "Equação",
        "ro" => "Ecuația",
        "ru" => "Уравнение",
        "sk" => "Rovnica",
        "sl" => "Enačba",
        "sr" => "Једначина",
        "sv" => "Ekvation",
        "tr" => "Denklem",
        "uk" => "Рівняння",
        _ => "Equation",
    }
}

/// A number without the brackets around it.
fn bare(number: &str) -> &str {
    [('(', ')'), ('[', ']')]
        .iter()
        .find_map(|(a, b)| number.strip_prefix(*a)?.strip_suffix(*b))
        .unwrap_or(number)
        .trim_end_matches(['.', ':'])
        .trim()
}

/// Counting on its way through a document.
struct Count<'c> {
    labels: Labels,
    count: usize,
    cx: &'c mut Cx,
}

impl Count<'_> {
    fn formula(&mut self, m: &mut Map<String, Value>, slide: Option<usize>) {
        // What is no text is reported when the element is read.
        let words = |key: &str| match m.get(key) {
            Some(Value::String(s)) => Ok(Some(s.trim().to_owned())),
            // A number is read as a text.
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(Value::Null) | None => Ok(None),
            Some(_) => Err(()),
        };
        let (Ok(label), Ok(pattern)) = (words("label"), words("numbering")) else {
            return;
        };
        let pattern = match (pattern, &label) {
            (Some(p), _) => p,
            (None, Some(_)) => "(1)".to_owned(),
            (None, None) => return,
        };
        if pattern.chars().count() > LONGEST {
            self.cx.key("numbering", |cx| {
                cx.error(
                    format!("the number of a formula has at most {LONGEST} characters"),
                    Some("a short one, such as \"(1)\"".to_owned()),
                );
            });
            return;
        }
        let mut number = String::new();
        if !pattern.is_empty() && !pattern.eq_ignore_ascii_case("none") {
            self.count += 1;
            number = counted(&pattern, self.count);
            m.insert("numbering".to_owned(), Value::String(number.clone()));
        }
        let Some(label) = label else { return };
        let wrong = if label.is_empty() || label.chars().count() > LONGEST {
            format!("a label has 1 to {LONGEST} characters")
        } else {
            match self.labels.names.entry(label) {
                Entry::Occupied(e) => {
                    format!("another formula already has the label \"{}\"", e.key())
                }
                Entry::Vacant(e) => {
                    e.insert(Target { number, slide });
                    return;
                }
            }
        };
        self.cx.key("label", |cx| cx.error(wrong, None));
    }

    fn walk(&mut self, v: &mut Value, slide: Option<usize>, whole: bool, depth: usize) {
        // The order in which the parts of a slide are read.
        const FIRST: [&str; 5] = ["content", "left", "equation", "right", "elements"];
        if depth > DEPTH {
            return;
        }
        match v {
            Value::Array(items) => {
                for (i, item) in items.iter_mut().enumerate() {
                    self.step(Err(i), |c| c.walk(item, slide, false, depth + 1));
                }
            }
            Value::Object(m) => {
                if m.get("type").and_then(Value::as_str) == Some("equation") {
                    self.formula(m, slide);
                    return;
                }
                let late = |k: &str| FIRST.iter().position(|f| *f == k).unwrap_or(FIRST.len());
                let mut parts: Vec<(&String, &mut Value)> = m
                    .iter_mut()
                    .filter(|(_, v)| v.is_array() || v.is_object())
                    .collect();
                parts.sort_by_key(|(k, _)| late(k));
                for (key, part) in parts {
                    self.step(Ok(key), |c| match part {
                        Value::Object(e) if whole && key == "equation" => c.formula(e, slide),
                        part => c.walk(part, slide, false, depth + 1),
                    });
                }
            }
            _ => {}
        }
    }

    /// Does something one step further down, so that a problem has its path.
    fn step(&mut self, to: Result<&str, usize>, then: impl FnOnce(&mut Self)) {
        self.cx.enter(to);
        then(self);
        self.cx.leave();
    }
}

/// Gives every formula that is to have a number its number, written out, and
/// collects the names of those that have one.
pub fn count(value: &mut Value, cx: &mut Cx) {
    let lang = value.get("lang").and_then(Value::as_str).unwrap_or("");
    let lang: String = lang.chars().take(LONGEST).collect();
    let mut c = Count {
        labels: Labels {
            lang,
            ..Labels::default()
        },
        count: 0,
        cx,
    };
    if let Some(Value::Array(slides)) = value.get_mut("slides") {
        for (i, slide) in slides.iter_mut().enumerate() {
            c.step(Ok("slides"), |c| {
                c.step(Err(i), |c| c.walk(slide, Some(i), true, 0));
            });
        }
    }
    // Where a new slide of a file comes to stand is not known yet.
    if let Some(Value::Array(changes)) = value.get_mut("changes") {
        for (i, change) in changes.iter_mut().enumerate() {
            if let Some(add) = change.get_mut("add") {
                c.step(Ok("changes"), |c| {
                    c.step(Err(i), |c| {
                        c.step(Ok("add"), |c| c.walk(add, None, true, 0));
                    });
                });
            }
        }
    }
    let labels = c.labels;
    cx.labels = labels;
}

/// Reads a reference: a link to the slide of the formula, or its number alone
/// if it stands on the same slide.
pub(crate) fn decode(m: &Map<String, Value>, cx: &mut Cx) -> Option<Span> {
    let e: RefEl = crate::decode::decode_map(m, cx, &["type"]);
    // A name that is missing was reported already.
    if !m.get("to").is_some_and(|v| v.is_string() || v.is_number()) {
        return None;
    }
    let to = e.to.trim();
    let Some(target) = cx.labels.names.get(to).cloned() else {
        let shown: String = to.chars().take(LONGEST).collect();
        let near =
            crate::decode::closest(to, cx.labels.names.keys().take(1000).map(String::as_str))
                .map(|c| format!("did you mean \"{c}\"?"));
        let hint = near
            .unwrap_or_else(|| "give the formula it leads to a \"label\" of that name".to_owned());
        cx.key("to", |cx| {
            cx.error(format!("no formula has the label \"{shown}\""), Some(hint));
        });
        return None;
    };
    if target.number.is_empty() {
        cx.key("to", |cx| {
            cx.error(
                "the formula has no number to refer to",
                Some("leave out \"numbering\": \"none\" there".to_owned()),
            );
        });
        return None;
    }
    let word = e.supplement.as_deref().unwrap_or(word(&cx.labels.lang));
    let text = match word.trim() {
        "" => bare(&target.number).to_owned(),
        // They stay together at the end of a line.
        word => format!("{word}\u{A0}{}", bare(&target.number)),
    };
    let text = Inline::plain(&text);
    let here = |i: usize| {
        let at = cx.pointer();
        let slide = format!("/slides/{i}");
        at == slide || at.starts_with(&format!("{slide}/"))
    };
    Some(match target.slide {
        Some(i) if !here(i) => Span::Link(Box::new(Link {
            to: format!("#{}", i + 1),
            text,
            tooltip: None,
            style: e.style,
        })),
        _ => Span::Styled(Box::new(Styled {
            text,
            kind: String::new(),
            style: e.style,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_count_or_stay() {
        for (pattern, n, shown) in [
            ("(1)", 3, "(3)"),
            ("Equation 1", 12, "Equation 12"),
            ("[01]", 3, "[03]"),
            ("(a)", 28, "(ab)"),
            ("A.", 2, "B."),
            ("(i)", 4, "(iv)"),
            ("I", 1994, "MCMXCIV"),
            // Chosen by the author.
            ("(2)", 1, "(2)"),
            ("(1.1)", 5, "(1.1)"),
            ("(11)", 5, "(11)"),
            ("(x)", 5, "(x)"),
            ("*", 2, "*"),
            ("main", 2, "main"),
        ] {
            assert_eq!(counted(pattern, n), shown, "{pattern}");
        }
        assert_eq!((bare("(3)"), bare("3."), bare("[iv]")), ("3", "3", "iv"));
    }
}
