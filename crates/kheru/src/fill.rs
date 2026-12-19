//! Data is filled into a document before the document is checked: the
//! slides are written once, the data changes.
//!
//! The work is done by `medu-template`, which Kheru shares with Medu and its
//! other siblings, so that a description with data reads the same for a PDF
//! and for a presentation. Here is only what is special to presentations:
//! where braces are text, where a value stands within a formula, and where
//! the data may give a whole object.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use medu_template::{Filler, Insertion, Place, Rules};
use serde_json::Value;

use crate::decode::Problem;

pub use medu_template::Limits as FillLimits;

/// The longest formula data is put into, in bytes.
const MAX_FORMULA: usize = 20_000;

/// A value of the data within a formula, held together by braces: a number
/// or a letter as it is, anything else as text. Its signs do not count as
/// notation.
fn as_tex(text: &str, at: &TexPlace) -> Result<String, String> {
    // Signs that steer, such as tabs and line ends, are spaces here.
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    match at.kind() {
        // The name of a colour or of an environment, or a length, as it is.
        TexKind::Name => {
            if let Some(odd) = text
                .chars()
                .find(|c| !c.is_ascii_alphanumeric() && !" #*.-!".contains(*c))
            {
                return Err(format!(
                    "\"{odd}\" cannot stand in the name of a colour or in a length of a formula"
                ));
            }
            return Ok(if at.waits() {
                format!("{{{text}}}")
            } else {
                text
            });
        }
        TexKind::Text => {
            let text = escaped(&text);
            return Ok(if at.waits() {
                format!("{{{text}}}")
            } else {
                text
            });
        }
        TexKind::Math => {}
    }
    let mut letters = text.chars();
    let one = letters.next().is_some_and(char::is_alphanumeric) && letters.next().is_none();
    let number = text.chars().any(|c| c.is_ascii_digit())
        && text.chars().all(|c| {
            c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '−' | ' ' | '\u{a0}' | '\u{202f}')
        });
    if one {
        return Ok(format!("{{{text}}}"));
    }
    if !number {
        return Ok(format!("{{\\text{{{}}}}}", escaped(&text)));
    }
    let mut out = String::from("{");
    for c in text.chars() {
        match c {
            // A comma within a number has no space after it.
            ',' => out.push_str("{,}"),
            ' ' | '\u{a0}' | '\u{202f}' => out.push_str("\\,"),
            _ => out.push(c),
        }
    }
    out.push('}');
    Ok(out)
}

/// Text within `\text{...}`.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '{' | '}' | '$' | '&' | '#' | '%' | '_' => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    out
}

/// What a pair of braces in a formula holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TexKind {
    Math,
    Text,
    Name,
}

/// Where in a formula a value is put. It follows what the author wrote.
#[derive(Default)]
struct TexPlace {
    open: Vec<TexKind>,
    /// What the command just before takes in its braces.
    next: Option<TexKind>,
}

impl TexPlace {
    fn kind(&self) -> TexKind {
        self.next
            .or_else(|| self.open.last().copied())
            .unwrap_or(TexKind::Math)
    }

    /// Whether the command just before waits for its braces.
    fn waits(&self) -> bool {
        self.next.is_some()
    }

    fn read(&mut self, tex: &str) {
        let mut chars = tex.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let mut name = String::new();
                    while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
                        name.push(c);
                    }
                    if name.is_empty() {
                        chars.next();
                    }
                    self.next = match name.as_str() {
                        "text" | "textrm" | "textnormal" | "mbox" | "textup" | "textbf"
                        | "textit" | "emph" | "texttt" => Some(TexKind::Text),
                        "color" | "textcolor" | "begin" | "end" | "hspace" => Some(TexKind::Name),
                        _ => None,
                    };
                }
                '{' => {
                    let within = match self.open.last() {
                        Some(TexKind::Text) => TexKind::Text,
                        _ => TexKind::Math,
                    };
                    self.open.push(self.next.take().unwrap_or(within));
                }
                '}' => {
                    self.open.pop();
                    self.next = None;
                }
                c if c.is_whitespace() => {}
                _ => self.next = None,
            }
        }
    }
}

/// Whether the braces in a text have a meaning of their own, as in
/// `A{{Prepare}}` of a diagram in the Mermaid notation.
fn is_notation(at: &Place) -> bool {
    match at.key {
        "diagram" => at.kind.is_none(),
        "source" => match at.kind {
            Some(kind) => kind == "diagram",
            None => parent(at.path) == Some("diagram"),
        },
        _ => false,
    }
}

/// The property that holds the object a property belongs to.
fn parent(path: &[String]) -> Option<&str> {
    path.len()
        .checked_sub(2)
        .and_then(|i| path.get(i))
        .map(String::as_str)
}

/// Whether a text is a formula: in an element, or as the `equation` of a
/// slide. A shape or a parameter may have such a name.
fn is_formula(at: &Place) -> bool {
    match at.key {
        // Nothing else has a `tex`; what it is in may itself be filled in.
        "tex" => matches!(at.kind, Some("equation" | "math")) || !is_free_name(at.path),
        "equation" => !is_free_name(at.path),
        _ => false,
    }
}

/// Whether the last name in a path is one the author chose: of a parameter,
/// or of a shape whose text is changed. A parameter, a component or a shape
/// may be called like a property, and a whole slide may be handed over as a
/// parameter; so what counts is where exactly the name stands. In doubt it is
/// a property: a formula takes data as text, and too much care does no harm.
fn is_free_name(path: &[String]) -> bool {
    let Some(i) = path.len().checked_sub(2) else {
        return false;
    };
    let above = &path[..i];
    match path[i].as_str() {
        // What a change is given, not something that is handed over and has
        // such a property.
        "texts" => {
            above.first().is_some_and(|p| p == "changes")
                && above.iter().skip(1).all(|p| is_control(p))
        }
        // What a component is given. The name of a component may be any.
        "with" => !above.iter().enumerate().any(|(n, p)| {
            let named = n == 1 && above[0] == "components";
            !named && matches!(p.as_str(), "with" | "params" | "let" | "texts" | "data")
        }),
        // The defaults of a component.
        "params" => i == 2 && above[0] == "components",
        _ => false,
    }
}

/// Whether a step of a path only says which of several things it is.
fn is_control(step: &str) -> bool {
    matches!(step, "content" | "else" | "empty") || step.bytes().all(|b| b.is_ascii_digit())
}

/// Whether the data may give a whole object: only as a value a change hands
/// to the placeholders of a file, which are only read as values again.
/// Anywhere else it would become a part of the presentation.
fn takes_objects(at: &Place) -> bool {
    let Some((first, rest)) = at.path.split_first() else {
        return false;
    };
    // The `with` of a change itself, not of something in it.
    first == "changes"
        && rest
            .iter()
            .find(|p| !is_control(p))
            .is_some_and(|p| p == "with")
}

/// How far the formula at hand was read, so that one with many placeholders
/// is not read from its beginning for each.
#[derive(Default)]
struct Reading {
    path: Vec<String>,
    before: String,
    place: TexPlace,
}

impl Reading {
    /// Where in the formula the text that is put in stands.
    fn place(&mut self, at: &Insertion) -> &TexPlace {
        let more = (self.path == at.path)
            .then(|| at.before.strip_prefix(self.before.as_str()))
            .flatten();
        let more = match more {
            Some(more) => more,
            None => {
                self.path = at.path.to_vec();
                self.before.clear();
                self.place = TexPlace::default();
                at.before
            }
        };
        self.place.read(more);
        self.before.push_str(more);
        &self.place
    }
}

/// The signs that steer a formula.
const NOTATION: [char; 10] = ['\\', '{', '}', '^', '_', '&', '%', '$', '#', '~'];

/// How much text is looked through at most to tell where formulas come from,
/// in bytes.
const MAX_COMPARED: usize = 200_000_000;

/// What is said about a formula that holds signs of the data.
const MIXED: &str = "this formula was put together with data before it was handed over, and signs of the data would be read as notation; write the formula where it stands and hand over only the values";

/// The names in an expression, and the words in its texts with them: one too
/// many does no harm here.
fn names(expression: &str) -> impl Iterator<Item = &str> {
    expression
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
}

/// The texts between the placeholders of a text, and the names in these.
/// Where it is not certain what is a placeholder, there are no texts between.
fn pieces(text: &str) -> (Vec<String>, Vec<&str>) {
    let mut between = Vec::new();
    let mut within = Vec::new();
    for (i, part) in text.split("{{").enumerate() {
        match part.split_once("}}") {
            Some((inner, after)) if i > 0 => {
                within.extend(names(inner));
                between.push(after.to_lowercase());
            }
            _ if i > 0 => within.extend(names(part)),
            _ => between.push(part.to_lowercase()),
        }
    }
    let certain = !text.contains("\\{{")
        && text.matches("{{").count() == text.matches("}}").count()
        && between.len() == text.matches("{{").count() + 1;
    if !certain {
        between.clear();
    }
    (between, within)
}

/// A text the document hands to its components, or calculates.
struct Handed<'d> {
    /// The names it takes its values from.
    from: Vec<&'d str>,
    /// What the author wrote around the values, in small letters. `None` if
    /// the text is nothing but one value.
    around: Option<Vec<String>>,
}

/// Where formulas come from that a component gets as a whole: straight from
/// the data, or put together from words of the document and values.
struct Origins<'d> {
    doc: &'d Value,
    /// The texts of the data that have signs that steer, as they are and in
    /// small letters.
    data: HashSet<Cow<'d, str>>,
    handed: Vec<Handed<'d>>,
    /// Under which names these are handed over.
    by_name: HashMap<&'d str, Vec<usize>>,
    /// The names in formulas that are nothing but one placeholder.
    formulas: Vec<&'d str>,
    /// Those and all they take their values from, once it is asked for.
    reached: Option<HashSet<&'d str>>,
    left: usize,
}

/// What is to be done with a formula.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// It is notation, and was meant to be.
    Formula,
    /// It is a value like any other, such as `19 %`.
    Value,
    /// Signs of the data would be read as notation.
    Mixed,
    /// There is too much to look through.
    TooMuch,
}

impl<'d> Origins<'d> {
    fn of(doc: &'d Value, data: Option<&'d Value>) -> Self {
        let mut texts = HashSet::new();
        for data in doc.get("data").into_iter().chain(data) {
            each_text(data, &mut |t| {
                if t.contains(NOTATION) {
                    texts.insert(Cow::Borrowed(t));
                    let small = t.to_lowercase();
                    if small != t {
                        texts.insert(Cow::Owned(small));
                    }
                }
            });
        }
        let mut origins = Self {
            doc,
            data: texts,
            handed: Vec::new(),
            by_name: HashMap::new(),
            formulas: Vec::new(),
            reached: None,
            left: MAX_COMPARED,
        };
        // Not by recursion, as below. With each value: the property it belongs
        // to, whether it is handed over, and whether it is an expression.
        let mut walk: Vec<(&Value, &str, bool, bool)> = Vec::new();
        for (key, part) in doc.as_object().into_iter().flatten() {
            if key != "data" {
                let calculated = key == "let";
                walk.push((part, key, calculated, calculated));
            }
        }
        while let Some((value, name, given, calculated)) = walk.pop() {
            match value {
                Value::String(text) => {
                    if given {
                        origins.hand(name, text, calculated);
                    }
                    if matches!(name, "tex" | "equation") && text.trim_start().starts_with("{{") {
                        origins.formulas.extend(pieces(text).1);
                    }
                }
                Value::Array(items) => {
                    walk.extend(items.iter().map(|v| (v, name, given, calculated)));
                }
                Value::Object(map) => {
                    // The name of what is gone through one by one.
                    if let Some(Value::String(list)) = map.get("in") {
                        let name = map.get("as").and_then(Value::as_str).unwrap_or("item");
                        origins.hand(name, list, true);
                    }
                    for (key, v) in map {
                        let calculated = calculated || key == "let";
                        let given =
                            given || calculated || matches!(key.as_str(), "with" | "params");
                        walk.push((v, key, given, calculated));
                    }
                }
                _ => {}
            }
        }
        origins
    }

    /// Remembers a text under the name it has.
    fn hand(&mut self, name: &'d str, text: &'d str, calculated: bool) {
        let handed = if calculated {
            Handed {
                from: names(text).collect(),
                around: None,
            }
        } else if text.contains("{{") {
            let (around, from) = pieces(text);
            let alone = around.len() == 2 && around.iter().all(String::is_empty);
            Handed {
                from,
                around: (!alone).then_some(around),
            }
        } else {
            return;
        };
        // Whoever takes a text out of an object or a list names the property
        // it belongs to, however deep that lies.
        self.by_name
            .entry(name)
            .or_default()
            .push(self.handed.len());
        self.handed.push(handed);
    }

    /// The names that a formula which is nothing but one placeholder may take
    /// its text from.
    fn reached(&mut self) -> &HashSet<&'d str> {
        if self.reached.is_none() {
            let mut names = HashSet::new();
            let mut to_do = self.formulas.clone();
            while let Some(name) = to_do.pop() {
                if names.insert(name) {
                    for i in self.by_name.get(name).into_iter().flatten() {
                        to_do.extend(&self.handed[*i].from);
                    }
                }
            }
            self.reached = Some(names);
        }
        self.reached.get_or_insert_default()
    }

    /// Whether a text that is put together from words and values within an
    /// object ends up as a formula: nobody asks again when it gets there.
    fn becomes_formula(&mut self, path: &[String]) -> bool {
        let name = path.iter().rfind(|p| !is_control(p));
        name.is_some_and(|n| self.reached().contains(n.as_str()))
    }

    fn spend(&mut self, bytes: usize) -> bool {
        let enough = self.left >= bytes;
        self.left = self.left.saturating_sub(bytes);
        enough
    }

    /// What the document says at a place, and how many steps lead there. The
    /// others lie inside of something that was handed over.
    fn written(&self, path: &[String]) -> (&'d str, usize) {
        let mut value = self.doc;
        let mut steps = 0;
        for step in path {
            let next = match value {
                Value::Object(map) => map.get(step),
                Value::Array(items) => step.parse().ok().and_then(|n: usize| items.get(n)),
                _ => None,
            };
            let Some(next) = next else { break };
            value = next;
            steps += 1;
        }
        (value.as_str().unwrap_or_default(), steps)
    }

    /// Judges a formula that stands at this place as a whole.
    fn judge(&mut self, formula: &str, path: &[String]) -> Verdict {
        if !formula.contains(NOTATION) {
            return Verdict::Formula;
        }
        let formula = formula.to_lowercase();
        // All texts whose values may have come here.
        let (written, steps) = self.written(path);
        let mut to_do: Vec<&str> = pieces(written).1;
        to_do.extend(path[steps..].iter().map(String::as_str));
        let mut seen_names: HashSet<&str> = HashSet::new();
        let mut seen = HashSet::new();
        let mut put_together = false;
        while let Some(name) = to_do.pop() {
            if !seen_names.insert(name) {
                continue;
            }
            let indexes = self.by_name.get(name).cloned().unwrap_or_default();
            if !self.spend(32 * (indexes.len() + 1)) {
                return Verdict::TooMuch;
            }
            for i in indexes {
                if !seen.insert(i) {
                    continue;
                }
                to_do.extend(self.handed[i].from.iter().copied());
                let length = self.handed[i].around.as_ref().map_or(0, |a| {
                    a.iter().map(String::len).sum::<usize>() + formula.len()
                });
                if !self.spend(length) {
                    return Verdict::TooMuch;
                }
                if let Some(around) = &self.handed[i].around
                    && fits(&formula, around)
                {
                    if NOTATION.iter().any(|sign| {
                        let own: usize = around.iter().map(|t| t.matches(*sign).count()).sum();
                        formula.matches(*sign).count() > own
                    }) {
                        return Verdict::Mixed;
                    }
                    put_together = true;
                }
            }
        }
        if put_together || self.data.contains(formula.as_str()) {
            return Verdict::Formula;
        }
        // What is left was calculated where it stands: a share in percent, an
        // amount of money, a list in one text.
        if formula
            .chars()
            .all(|c| !NOTATION.contains(&c) || matches!(c, '%' | '$'))
        {
            return Verdict::Value;
        }
        // Or the author wrote it into the expression itself.
        if written.to_lowercase().contains(&formula) {
            return Verdict::Formula;
        }
        Verdict::Mixed
    }
}

/// Whether a text may be these pieces with something between each two. No
/// pieces at all fit everything.
fn fits(text: &str, pieces: &[String]) -> bool {
    let Some((first, others)) = pieces.split_first() else {
        return true;
    };
    let Some(mut rest) = text.strip_prefix(first.as_str()) else {
        return false;
    };
    let Some((last, middle)) = others.split_last() else {
        return rest.is_empty();
    };
    for piece in middle {
        match rest.split_once(piece.as_str()) {
            Some((_, after)) => rest = after,
            None => return false,
        }
    }
    rest.ends_with(last.as_str())
}

/// Goes through all texts of a value.
fn each_text<'v>(value: &'v Value, f: &mut impl FnMut(&'v str)) {
    // Not by recursion: the data may be nested deeply.
    let mut open = vec![value];
    while let Some(value) = open.pop() {
        match value {
            Value::String(t) => f(t),
            Value::Array(items) => open.extend(items),
            Value::Object(map) => open.extend(map.values()),
            _ => {}
        }
    }
}

/// Tells the compiler that a closure works for texts of any lifetime.
fn asked<F>(f: F) -> F
where
    F: for<'i> Fn(&Insertion<'i>) -> Result<Cow<'i, str>, String>,
{
    f
}

/// Whether a document asks for data to be filled in.
pub fn is_template(doc: &Value) -> bool {
    medu_template::is_template(doc)
}

/// Fills the data into a document and resolves repetition, conditions and
/// components. `data` given by the caller is laid over the document's own
/// `data`, key by key. The result has no `data`, `let` and `components`
/// left. With it comes what fills the texts of a file that is changed from
/// the same values, within what is left of the limits.
pub fn expand(
    doc: &Value,
    data: Option<&Value>,
    limits: &FillLimits,
) -> Result<(Value, Filler), Vec<Problem>> {
    let reading = RefCell::new(Reading::default());
    let origins = RefCell::new(None);
    let put = asked(|at| {
        let place = Place {
            key: at.key,
            path: at.path,
            kind: at.kind,
        };
        if !is_formula(&place) {
            let handed = || at.path.iter().any(|p| p == "with" || p == "params");
            if !at.own && !at.whole && at.text.contains(NOTATION) && handed() {
                let mut origins = origins.borrow_mut();
                let origins = origins.get_or_insert_with(|| Origins::of(doc, data));
                if origins.becomes_formula(at.path) {
                    return Err(MIXED.into());
                }
            }
            return Ok(Cow::Borrowed(at.text));
        }
        if at.whole {
            // A formula that comes from the data as a whole is read as one.
            // Values in one that was put together earlier would be read as
            // notation too, and nobody can tell them apart any more.
            if at.own {
                return Ok(Cow::Borrowed(at.text));
            }
            let mut origins = origins.borrow_mut();
            let origins = origins.get_or_insert_with(|| Origins::of(doc, data));
            match origins.judge(at.text, at.path) {
                Verdict::Formula => {}
                Verdict::Value => return as_tex(at.text, &TexPlace::default()).map(Cow::Owned),
                Verdict::Mixed => return Err(MIXED.into()),
                Verdict::TooMuch => {
                    return Err(
                        "the document hands over too many texts to tell which of them are formulas; write the formulas where they stand and hand over only the values"
                            .into(),
                    );
                }
            }
            return Ok(Cow::Borrowed(at.text));
        }
        // What the document hands to its own component is notation: only a
        // number is held together, so that x^{{n}} with 12 is x to the 12th.
        if at.own && at.text.parse::<f64>().is_err() {
            return Ok(Cow::Borrowed(at.text));
        }
        if at.before.len() > MAX_FORMULA {
            return Err("the formula is too long to put data into it".into());
        }
        as_tex(at.text, reading.borrow_mut().place(at)).map(Cow::Owned)
    });
    medu_template::expand_by(
        doc,
        data,
        limits,
        Rules {
            guard: Some(&put),
            raw: Some(&is_notation),
            objects: Some(&takes_objects),
            every: Some(&is_formula),
        },
    )
    .map_err(|problems| problems.into_iter().map(Problem::from).collect())
}

impl From<medu_template::Problem> for Problem {
    fn from(p: medu_template::Problem) -> Self {
        Self {
            path: p.path,
            message: p.message,
            hint: p.hint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fill(doc: Value) -> Result<Value, Vec<Problem>> {
        expand(&doc, None, &FillLimits::default()).map(|(filled, _)| filled)
    }

    fn ok(doc: Value) -> Value {
        fill(doc).unwrap_or_else(|p| panic!("{p:?}"))
    }

    fn first_problem(doc: Value) -> Problem {
        fill(doc).expect_err("problems").remove(0)
    }

    #[test]
    fn values_in_text() {
        let out = ok(json!({
            "data": {"name": "Ada", "order": {"id": 42}, "tags": ["a", "b"]},
            "content": ["Dear {{name}}, order {{ order.id }}: {{join(tags, ' and ')}}. \\{{not}}"]
        }));
        assert_eq!(out["content"][0], "Dear Ada, order 42: a and b. {{not}}");
        assert!(out.get("data").is_none());
    }

    #[test]
    fn a_lone_placeholder_keeps_its_kind() {
        let out = ok(json!({
            "data": {"n": 3, "cols": ["1fr", "auto"], "flag": true},
            "content": [{"columns": "{{cols}}", "count": "{{n}}", "on": "{{flag}}", "sum": "{{n + 0.5}}"}]
        }));
        assert_eq!(out["content"][0]["columns"], json!(["1fr", "auto"]));
        assert_eq!(out["content"][0]["count"], json!(3));
        assert_eq!(out["content"][0]["on"], json!(true));
        assert_eq!(out["content"][0]["sum"], json!(3.5));
    }

    #[test]
    fn data_is_not_read_as_a_template() {
        let out = ok(json!({
            "data": {"evil": "{{secret}}", "secret": "x"},
            "content": ["{{evil}}", "say {{evil}}"]
        }));
        assert_eq!(out["content"][0], "{{secret}}");
        assert_eq!(out["content"][1], "say {{secret}}");
    }

    #[test]
    fn arithmetic_is_decimal() {
        let out = ok(json!({
            "data": {"items": [{"qty": 3, "price": 19.99}, {"qty": 1, "price": 0.01}], "rate": 0.19},
            "lang": "de",
            "content": [
                "{{ sum(items.*.price) }}",
                "{{ items.0.qty * items.0.price | currency:EUR }}",
                "{{ (0.1 + 0.2) == 0.3 }}",
                "{{ rate | percent }}",
                "{{ 1234567.891 | number:2 }}",
                "{{ round(2.675, 2) }} {{ avg(items.*.qty) }} {{ max(items.*.price) }} {{ count(items) }}",
                "{{ -items.0.qty + 10 / 4 }}"
            ]
        }));
        assert_eq!(out["content"][0], json!(20));
        assert_eq!(out["content"][1], "59,97\u{a0}\u{20ac}");
        assert_eq!(out["content"][2], json!(true));
        assert_eq!(out["content"][3], "19\u{a0}%");
        assert_eq!(out["content"][4], "1.234.567,89");
        assert_eq!(out["content"][5], "2.68 2 19.99 2");
        assert_eq!(out["content"][6], json!(-0.5));
    }

    #[test]
    fn repetition() {
        let out = ok(json!({
            "data": {"items": [{"name": "A", "price": 1}, {"name": "B", "price": 2}]},
            "content": [
                "before",
                {"type": "each", "in": "items", "as": "it", "index": "n",
                 "content": ["{{n}}. {{it.name}}", {"type": "space"}]},
                {"type": "table", "rows": [
                    {"type": "each", "in": "items", "content": [["{{item.name}}", "{{item.price | number:2}}"]]},
                    ["Total", "{{sum(items.*.price)}}"]
                ]},
                {"type": "each", "in": "nothing | default:''", "content": ["x"], "empty": ["none"]}
            ]
        }));
        let content = out["content"].as_array().expect("content");
        assert_eq!(content[0], "before");
        assert_eq!(content[1], "1. A");
        assert_eq!(content[3], "2. B");
        assert_eq!(
            content[5]["rows"],
            json!([["A", "1.00"], ["B", "2.00"], ["Total", 3]])
        );
        assert_eq!(content[6], "none");
    }

    #[test]
    fn conditions() {
        let out = ok(json!({
            "data": {"total": 1500, "customer": {"vat": ""}, "paid": false},
            "content": [
                {"type": "if", "test": "total > 1000 and not paid", "content": ["big"], "else": ["small"]},
                {"type": "if", "test": "customer.vat", "content": ["has vat"], "else": ["no vat"]},
                {"type": "if", "test": "customer.missing.deep", "content": ["yes"]},
                {"type": "if", "test": "total == '1500'", "content": "same"}
            ]
        }));
        assert_eq!(out["content"], json!(["big", "no vat", "same"]));
    }

    #[test]
    fn components() {
        let out = ok(json!({
            "data": {"company": "Example Ltd", "people": [{"n": "Ada"}, {"n": "Bob"}]},
            "components": {
                "badge": {
                    "params": {"label": "?", "color": "#ccc"},
                    "content": [{"type": "block", "fill": "{{color}}", "content": "{{label}} at {{company}}"}]
                },
                "pair": {"content": [{"type": "use", "component": "badge"}, {"type": "use", "component": "badge", "with": {"label": "two"}}]}
            },
            "content": [
                {"type": "each", "in": "people", "as": "p", "content": [
                    {"type": "use", "component": "badge", "with": {"label": "{{p.n}}"}}
                ]},
                {"type": "use", "component": "pair"}
            ]
        }));
        let content = out["content"].as_array().expect("content");
        assert_eq!(content[0]["content"], "Ada at Example Ltd");
        assert_eq!(content[0]["fill"], "#ccc");
        assert_eq!(content[1]["content"], "Bob at Example Ltd");
        assert_eq!(content[2]["content"], "? at Example Ltd");
        assert_eq!(content[3]["content"], "two at Example Ltd");
        assert!(out.get("components").is_none());
    }

    #[test]
    fn loop_variables_stay_outside_components() {
        let p = first_problem(json!({
            "data": {"people": [1]},
            "components": {"c": {"content": ["{{p}}"]}},
            "content": [{"type": "each", "in": "people", "as": "p", "content": [{"type": "use", "component": "c"}]}]
        }));
        assert_eq!(p.path, "/components/c/content/0");
    }

    #[test]
    fn dates_and_defaults() {
        let out = ok(json!({
            "data": {"due": "2026-12-18"},
            "lang": "de",
            "content": ["{{due | date}}", "{{due | date:short}}", "{{due | date:'DD/MM/YY'}}",
                        "{{missing | default:'n/a'}}", "{{missing.deep | default:0}}", "{{'abc' | upper}}"]
        }));
        assert_eq!(
            out["content"],
            json!([
                "18. Dezember 2026",
                "18.12.2026",
                "18/12/26",
                "n/a",
                0,
                "ABC"
            ])
        );
    }

    #[test]
    fn calculated_values() {
        let out = ok(json!({
            "data": {"rate": 0.19, "items": [{"qty": 6.5, "price": 96}, {"qty": 620, "price": 0.42}, {"qty": 2, "price": 329}]},
            "let": {
                "total": "net + tax",
                "tax": "round(net * rate, 2)",
                "net": "sum(amounts)",
                "amounts": "round(items.*.qty * items.*.price, 2)"
            },
            "content": [
                "{{amounts}}", "{{net}}", "{{tax}}", "{{total}}",
                {"type": "each", "in": "items", "as": "it", "let": {"amount": "it.qty * it.price", "double": "amount * 2"},
                 "content": ["{{it.qty}} x {{it.price}} = {{amount}} ({{double}})"]},
                "{{sum(items.*.qty * 2)}} {{join(10 - items.*.qty, ' ')}}"
            ]
        }));
        let c = out["content"].as_array().expect("content");
        assert_eq!(c[0], json!([624, 260.4, 658]));
        assert_eq!(c[1], json!(1542.4));
        assert_eq!(c[2], json!(293.06));
        assert_eq!(c[3], json!(1835.46));
        assert_eq!(c[4], "6.5 x 96 = 624 (1248)");
        assert_eq!(c[7], "1257 3.5 -610 8");
        assert!(out.get("let").is_none());

        let p = first_problem(json!({"let": {"a": "b + 1", "b": "a + 1"}, "content": []}));
        assert!(p.message.contains("from itself"));
        let p = first_problem(json!({"let": {"a": "nope + 1"}, "content": []}));
        assert_eq!(p.path, "/let/a");
        let p =
            first_problem(json!({"data": {"x": [1, 2], "y": [1]}, "content": ["{{sum(x * y)}}"]}));
        assert!(p.message.contains("equally long"));
    }

    #[test]
    fn caller_data_wins() {
        let doc = json!({"data": {"a": 1, "b": 2}, "content": ["{{a}}{{b}}"]});
        let out = expand(&doc, Some(&json!({"a": 9})), &FillLimits::default()).expect("ok");
        assert_eq!(out.0["content"][0], "92");
    }

    #[test]
    fn problems_say_where_and_why() {
        let p = first_problem(json!({"data": {"total": 1}, "content": ["a", "{{totl}}"]}));
        assert_eq!(p.path, "/content/1");
        assert!(p.message.contains("totl"));
        assert!(p.hint.expect("hint").contains("total"));

        let p = first_problem(json!({"data": {"a": {"bc": 1}}, "content": ["{{a.bd}}"]}));
        assert!(p.hint.expect("hint").contains("bc"));

        let p = first_problem(json!({"data": {}, "content": ["{{1 +}}"]}));
        assert!(p.message.contains("ends too early"), "{}", p.message);

        let p = first_problem(json!({"data": {}, "content": ["{{1 / 0}}"]}));
        assert!(p.message.contains("zero"));

        let p = first_problem(json!({"data": {}, "content": ["text {{ open"]}));
        assert!(p.message.contains("not closed"));

        let p = first_problem(json!({"data": {"x": 1}, "content": ["{{x | curency:EUR}}"]}));
        assert!(p.message.contains("currency"), "{}", p.message);

        let p = first_problem(json!({"data": {"x": "abc"}, "content": ["{{x * 2}}"]}));
        assert!(p.message.contains("not a number"));

        let p = first_problem(json!({"data": {"l": [1]}, "content": ["list: {{l}}"]}));
        assert!(p.message.contains("join()"));

        let p = first_problem(json!({"data": {}, "content": [{"type": "each", "inn": "x"}]}));
        assert_eq!(p.path, "/content/0/inn");

        let p =
            first_problem(json!({"data": {}, "content": [{"type": "use", "component": "nope"}]}));
        assert!(p.message.contains("nope"));

        let p = first_problem(
            json!({"data": {}, "components": {"a": {"content": [{"type": "use", "component": "a"}]}},
            "content": [{"type": "use", "component": "a"}]}),
        );
        assert!(p.message.contains("uses itself"));
    }

    #[test]
    fn output_is_bounded() {
        // Every level multiplies by a hundred: 100^5 values if nothing stops it.
        let list: Vec<u32> = (0..100).collect();
        let mut body = json!(["x"]);
        for _ in 0..5 {
            body = json!([{"type": "each", "in": "l", "content": body}]);
        }
        let doc = json!({"data": {"l": list}, "content": body});
        let limits = FillLimits {
            max_nodes: 50_000,
            ..FillLimits::default()
        };
        let started = std::time::Instant::now();
        let problems = expand(&doc, None, &limits).expect_err("too large");
        assert!(problems[0].message.contains("more than 50000 values"));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn work_is_bounded() {
        let list: Vec<u32> = (0..10_000).collect();
        let many: Vec<Value> = (0..2000).map(|_| json!("{{sum(l)}}")).collect();
        let doc = json!({"data": {"l": list}, "content": many});
        let limits = FillLimits {
            max_work: 100_000,
            ..FillLimits::default()
        };
        let problems = expand(&doc, None, &limits).expect_err("too much work");
        assert!(problems[0].message.contains("too much calculation"));
    }

    #[test]
    fn hostile_expressions() {
        let deep = format!("{}1{}", "(".repeat(500), ")".repeat(500));
        let negs = format!("{}1", "-".repeat(900));
        let nots = format!("{}1", "not ".repeat(240));
        let long = "1+".repeat(2000);
        for expr in [
            deep.as_str(),
            negs.as_str(),
            nots.as_str(),
            long.as_str(),
            "a.b.",
            "|",
            "((",
            "'",
            "1 2",
            "sum(",
            "x | number:99",
            "x.*.*.*",
            "9999999999999999999999999999999999999999 * 9",
        ] {
            let doc = json!({"data": {"x": [[1]]}, "content": [format!("{{{{{expr}}}}}")]});
            assert!(fill(doc).is_err(), "{expr}");
        }
    }
}
