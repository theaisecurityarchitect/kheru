//! Style sheets of SVG pictures: which properties an element has.

use std::collections::HashSet;

use kheru_ooxml::xml::Element;

/// The most rules of a picture.
const MAX_RULES: usize = 20_000;
/// The properties that can be written in a style in another case.
const NAMES: [&str; 63] = [
    "alignment-baseline",
    "baseline-shift",
    "clip-path",
    "clip-rule",
    "color",
    "color-interpolation-filters",
    "cx",
    "cy",
    "d",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-color",
    "flood-opacity",
    "lighting-color",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "marker",
    "marker-end",
    "marker-mid",
    "marker-start",
    "mask",
    "mask-type",
    "mix-blend-mode",
    "opacity",
    "overflow",
    "paint-order",
    "r",
    "rx",
    "ry",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-anchor",
    "text-decoration",
    "text-decoration-line",
    "transform",
    "transform-box",
    "transform-origin",
    "vector-effect",
    "visibility",
    "white-space",
    "width",
    "word-spacing",
    "writing-mode",
    "x",
    "y",
];

/// A property and its value.
pub type Property<'a> = (&'a str, &'a str);

/// What one step of a selector asks of an element.
#[derive(Debug, Default, PartialEq)]
struct Asked {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    /// Whether the next step has to hold for the element right around.
    right_inside: bool,
}

impl Asked {
    fn read(text: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut rest = text;
        while !rest.is_empty() {
            let mark = rest.chars().next().filter(|c| matches!(c, '.' | '#'));
            let body = &rest[mark.map_or(0, char::len_utf8)..];
            let end = body.find(['.', '#']).unwrap_or(body.len());
            let name = &body[..end];
            let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
            if name != "*" && (name.is_empty() || !name.chars().all(plain)) {
                return None;
            }
            match mark {
                Some('.') => out.classes.push(name.to_owned()),
                Some(_) => out.id = Some(name.to_owned()),
                None if name != "*" => out.tag = Some(name.to_owned()),
                None => {}
            }
            rest = &body[end..];
        }
        Some(out)
    }

    fn fits(&self, e: &Element) -> bool {
        self.tag.as_deref().is_none_or(|t| t == e.local())
            && self.id.as_deref().is_none_or(|i| e.attr("id") == Some(i))
            && (self.classes.is_empty() || {
                let of = e.attr("class").unwrap_or_default();
                self.classes
                    .iter()
                    .all(|c| of.split_ascii_whitespace().any(|o| o == c))
            })
    }
}

struct Rule {
    /// From the element outwards.
    asked: Vec<Asked>,
    weight: (usize, usize, usize),
    /// Where its properties are.
    body: usize,
}

/// All style sheets of a picture.
#[derive(Default)]
pub struct Sheet {
    rules: Vec<Rule>,
    bodies: Vec<String>,
    /// Whether something of them was not understood.
    pub strange: bool,
}

/// Text without comments. A quote inside of one counts for nothing.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        out.push(' ');
        rest = rest[at + 2..].split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out
}

/// Text without the space and the comments around it.
fn bare(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        match text.strip_prefix("/*") {
            Some(rest) => text = rest.split_once("*/").map_or("", |r| r.1),
            None => break,
        }
    }
    // Comments have no comments in them: they are passed from the front.
    let bytes = text.as_bytes();
    let (mut at, mut end) = (0, 0);
    let mut quote = None;
    while let Some(b) = bytes.get(at) {
        if quote.is_none() && bytes[at..].starts_with(b"/*") {
            at = text[at + 2..].find("*/").map_or(text.len(), |n| at + n + 4);
            continue;
        }
        match quote {
            Some(q) if q == *b => quote = None,
            None if matches!(b, b'"' | b'\'') => quote = Some(*b),
            _ => {}
        }
        at += 1;
        if !b.is_ascii_whitespace() {
            end = at;
        }
    }
    &text[..end]
}

/// The parts of a list. What stands in quotes, brackets and comments is not
/// taken apart.
fn parts(body: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(body);
    std::iter::from_fn(move || {
        let text = rest?;
        let (mut quote, mut open) = (None, 0usize);
        let mut at = 0;
        let bytes = text.as_bytes();
        while let Some(b) = bytes.get(at) {
            match (quote, b) {
                (Some(q), b) if q == *b => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') => quote = Some(*b),
                (None, b'/') if bytes.get(at + 1) == Some(&b'*') => {
                    let end = text[at + 2..].find("*/");
                    at = end.map_or(text.len(), |n| at + n + 4);
                    continue;
                }
                (None, b'(') => open += 1,
                (None, b')') => open = open.saturating_sub(1),
                (None, b';') if open == 0 => {
                    rest = Some(&text[at + 1..]);
                    return Some(&text[..at]);
                }
                _ => {}
            }
            at += 1;
        }
        rest = None;
        Some(text)
    })
}

/// The properties of a list, those that are important told apart.
fn list(body: &str) -> impl Iterator<Item = (&str, &str, bool)> {
    parts(body).filter_map(|one| {
        let (name, value) = bare(one).split_once(':')?;
        let name = bare(name);
        let known = NAMES.iter().find(|n| n.eq_ignore_ascii_case(name));
        let name = known.copied().unwrap_or(name);
        let value = bare(value);
        let (value, important) = match value.rsplit_once('!') {
            Some((v, word)) if bare(word).eq_ignore_ascii_case("important") => (bare(v), true),
            _ => (value, false),
        };
        Some((name, value, important))
    })
}

impl Sheet {
    pub fn add(&mut self, text: &str) {
        let text = plain(text);
        // Such marks stand around the rules of old files.
        let text = text.replace("<!--", " ").replace("-->", " ");
        for rule in text.split('}') {
            let Some((selectors, body)) = rule.split_once('{') else {
                self.strange |= !rule.trim().is_empty();
                continue;
            };
            let at = self.bodies.len();
            self.bodies.push(body.to_owned());
            for selector in selectors.split(',') {
                if self.rules.len() >= MAX_RULES {
                    self.strange = true;
                    return;
                }
                match Self::selector(selector) {
                    Some(asked) => {
                        let sum = |f: &dyn Fn(&Asked) -> usize| asked.iter().map(f).sum();
                        let weight = (
                            sum(&|a| usize::from(a.id.is_some())),
                            sum(&|a| a.classes.len()),
                            sum(&|a| usize::from(a.tag.is_some())),
                        );
                        self.rules.push(Rule {
                            asked,
                            weight,
                            body: at,
                        });
                    }
                    None => self.strange = true,
                }
            }
        }
    }

    fn selector(text: &str) -> Option<Vec<Asked>> {
        let text = text.replace('>', " > ");
        let mut out: Vec<Asked> = Vec::new();
        let mut inside = false;
        for word in text.split_ascii_whitespace() {
            if word == ">" {
                inside = true;
                continue;
            }
            let mut one = Asked::read(word)?;
            one.right_inside = std::mem::take(&mut inside);
            out.push(one);
        }
        out.reverse();
        (!out.is_empty() && !inside).then_some(out)
    }

    /// Puts the rules in order; has to be called after the last sheet.
    pub fn sort(&mut self) {
        self.rules.sort_by_key(|r| r.weight);
    }

    /// The properties of an element in the order they count, the last one
    /// most. `around` are the elements around it, the nearest first.
    pub fn properties<'a>(
        &'a self,
        e: &'a Element,
        around: &dyn Fn(usize) -> Option<&'a Element>,
    ) -> Vec<Property<'a>> {
        let mut out: Vec<Property<'a>> = e
            .attrs
            .iter()
            // The short forms are for styles only.
            .filter(|a| a.ns.is_none() && !matches!(&*a.name, "style" | "marker" | "font"))
            .map(|a| (a.name.as_str(), a.value.trim()))
            .collect();
        let mut important = Vec::new();
        let mut put = |body: &'a str| {
            for (name, value, strong) in list(body) {
                if strong {
                    important.push((name, value));
                } else {
                    out.push((name, value));
                }
            }
        };
        // A list that fits by several rules counts where the last one is.
        let mut seen = HashSet::new();
        let fits = self.rules.iter().rev().filter(|r| r.fits(e, around));
        let mut bodies: Vec<usize> = fits.map(|r| r.body).filter(|b| seen.insert(*b)).collect();
        bodies.reverse();
        for body in bodies {
            put(&self.bodies[body]);
        }
        if let Some(own) = e.attr("style") {
            put(own);
        }
        out.extend(important);
        out
    }
}

impl Rule {
    fn fits<'a>(&self, e: &Element, around: &dyn Fn(usize) -> Option<&'a Element>) -> bool {
        let mut steps = self.asked.iter();
        let Some(first) = steps.next() else {
            return false;
        };
        if !first.fits(e) {
            return false;
        }
        // All the levels the steps up to here may end at: with the nearest
        // one alone, a later step might find nothing.
        let mut direct = first.right_inside;
        let mut from = vec![0];
        for step in steps {
            let mut next = Vec::new();
            let mut ends = from.into_iter().peekable();
            let Some(mut level) = ends.peek().copied() else {
                return false;
            };
            while let Some(outer) = around(level) {
                let open = if direct {
                    while ends.next_if(|n| *n < level).is_some() {}
                    ends.peek() == Some(&level)
                } else {
                    true
                };
                if open && step.fits(outer) {
                    next.push(level + 1);
                }
                level += 1;
            }
            from = next;
            direct = step.right_inside;
        }
        !from.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(sheet: &str, e: &Element, around: &[Element], name: &str) -> Option<String> {
        let mut s = Sheet::default();
        s.add(sheet);
        s.sort();
        s.properties(e, &|i| around.get(i))
            .iter()
            .rev()
            .find(|p| p.0 == name)
            .map(|p| p.1.to_owned())
    }

    #[test]
    fn the_rule_that_says_more_counts() {
        let mut e = Element::new("rect", "");
        e.set_attr("class", "a b");
        e.set_attr("id", "x");
        e.set_attr("fill", "blue");
        let g = [Element::new("g", ""), Element::new("svg", "")];
        let fill = |sheet: &str| of(sheet, &e, &g, "fill");
        assert_eq!(fill("").as_deref(), Some("blue"));
        assert_eq!(
            fill(".a.b{fill:red} .a{fill:green}").as_deref(),
            Some("red")
        );
        assert_eq!(
            fill("#x{fill:red} rect{fill:green}").as_deref(),
            Some("red")
        );
        assert_eq!(
            fill("rect{fill:red!important} #x{fill:green}").as_deref(),
            Some("red")
        );
        assert_eq!(fill("svg rect{fill:red}").as_deref(), Some("red"));
        assert_eq!(fill("svg > rect{fill:red}").as_deref(), Some("blue"));
        assert_eq!(fill("g>rect /* } */{fill:red}").as_deref(), Some("red"));
        assert_eq!(fill("circle, .b{fill:red}").as_deref(), Some("red"));
        assert_eq!(fill("a{} rect{FILL:red}").as_deref(), Some("red"));
        // Short forms are no attributes.
        e.set_attr("marker", "url(#m)");
        assert_eq!(of("", &e, &g, "marker"), None);
        let style = "/* a:b; */ Fill /**/ : /* ; */ red /* ) */; d: path('M0;0') ! important";
        e.set_attr("style", style);
        assert_eq!(of("", &e, &g, "fill").as_deref(), Some("red"));
        assert_eq!(of("", &e, &g, "d").as_deref(), Some("path('M0;0')"));
    }

    #[test]
    fn a_rule_looks_further_out_if_the_nearest_does_not_fit() {
        let of_class = |c: &str| {
            let mut g = Element::new("g", "");
            g.set_attr("class", c);
            g
        };
        let around = [of_class("a"), of_class("b"), of_class("a"), of_class("c")];
        let e = Element::new("rect", "");
        for (rule, fits) in [
            (".c > g rect", true),
            (".c > .a rect", true),
            (".b > .a > rect", true),
            (".c > .b rect", false),
            (".c .a .b rect", true),
            (".c > .a > .b > .a > rect", true),
            (".c > .b > .a > rect", false),
            (".a .c rect", false),
            ("g g g g g rect", false),
        ] {
            let found = of(&format!("{rule}{{fill:red}}"), &e, &around, "fill");
            assert_eq!(found.is_some(), fits, "{rule}");
        }
    }

    #[test]
    fn a_list_counts_once_where_its_last_rule_is() {
        let mut e = Element::new("rect", "");
        e.set_attr("id", "x");
        let mut s = Sheet::default();
        s.add("rect,rect,*,#x{fill:red;stroke:blue} rect{fill:green}");
        s.sort();
        let all = s.properties(&e, &|_| None);
        assert_eq!(all.len(), 4, "{all:?}");
        assert_eq!(all[2..], [("fill", "red"), ("stroke", "blue")]);
    }

    #[test]
    fn what_is_not_understood_is_noted() {
        for (sheet, strange) in [
            ("a{b:c}", false),
            ("a:hover{b:c}", true),
            ("a[b]{c:d}", true),
        ] {
            let mut s = Sheet::default();
            s.add(sheet);
            assert_eq!(s.strange, strange, "{sheet}");
        }
    }

    /// Found by a fuzzer.
    #[test]
    fn letters_of_several_bytes_are_passed_whole() {
        for (text, clean) in [
            ("Ō", "Ō"),
            (" /* ü */ \u{65e5}\u{672c} é /* ō */ ", "\u{65e5}\u{672c} é"),
            ("\"/* Ō */\" ", "\"/* Ō */\""),
        ] {
            assert_eq!(bare(text), clean);
        }
        let mut s = Sheet::default();
        s.add("rect{fill:Ō;stroke:é/*ü*/}");
        s.sort();
        let rect = Element::new("rect", "");
        let all = s.properties(&rect, &|_| None);
        assert_eq!(all[..], [("fill", "Ō"), ("stroke", "é")]);
    }
}
