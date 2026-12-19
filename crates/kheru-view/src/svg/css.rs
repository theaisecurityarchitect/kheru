//! Style sheets of SVG pictures: which properties an element has.

use kheru_ooxml::xml::Element;

/// The most rules of a picture.
const MAX_RULES: usize = 20_000;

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

/// The properties of a list, those that are important told apart.
fn list(body: &str) -> impl Iterator<Item = (&str, &str, bool)> {
    body.split(';').filter_map(|one| {
        let (name, value) = one.split_once(':')?;
        let value = value.trim();
        let (value, important) = match value.rsplit_once('!') {
            Some((v, word)) if word.trim().eq_ignore_ascii_case("important") => (v.trim(), true),
            _ => (value, false),
        };
        Some((name.trim(), value, important))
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
            .filter(|a| a.ns.is_none() && a.name != "style")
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
        for rule in &self.rules {
            if rule.fits(e, around) {
                put(&self.bodies[rule.body]);
            }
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
        let mut direct = first.right_inside;
        let mut level = 0;
        for step in steps {
            loop {
                let Some(outer) = around(level) else {
                    return false;
                };
                level += 1;
                if step.fits(outer) {
                    break;
                }
                if direct {
                    return false;
                }
            }
            direct = step.right_inside;
        }
        true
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
}
