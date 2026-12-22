//! Turns JSON into the model and describes the model as a JSON Schema.
//!
//! Every model type is declared once with a macro of this module. The
//! declaration gives the Rust type, its decoder and its schema, so the three
//! cannot drift apart. Decoding does not stop at the first mistake: it
//! collects every problem with the path to the value, the reason and, where
//! one can be guessed, a suggestion.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Map, Value, json};

/// One thing that is wrong with a presentation, or worth a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Where the value is, as a JSON Pointer such as `/slides/3/title`.
    /// Empty for the presentation itself.
    pub path: String,
    /// What is wrong.
    pub message: String,
    /// How to put it right, if Kheru can tell.
    pub hint: Option<String>,
}

impl Problem {
    /// A problem without a hint.
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            hint: None,
        }
    }

    /// The same problem with a hint.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The problem as a JSON object.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("path".into(), json!(self.path));
        m.insert("message".into(), json!(self.message));
        if let Some(h) = &self.hint {
            m.insert("hint".into(), json!(h));
        }
        Value::Object(m)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.path.is_empty() {
            "(presentation)"
        } else {
            &self.path
        };
        write!(f, "{path}: {}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

/// The most problems reported for one presentation.
pub const MAX_PROBLEMS: usize = 100;

#[derive(Debug, Clone)]
enum Seg {
    Key(String),
    Index(usize),
}

/// The state of a decoding run: where we are and what went wrong so far.
#[derive(Debug, Default)]
pub struct Cx {
    path: Vec<Seg>,
    problems: Vec<Problem>,
    dropped: usize,
    /// The deepest nesting of elements allowed.
    pub max_depth: usize,
    depth: usize,
    /// The names of the icons the document brings along, in their order:
    /// they may be used before they are read.
    pub icons: Vec<String>,
    /// The formulas references may lead to.
    pub labels: crate::refs::Labels,
}

impl Cx {
    /// A fresh run.
    pub fn new(max_depth: usize) -> Self {
        Self {
            max_depth,
            ..Self::default()
        }
    }

    /// The path to the current value as a JSON Pointer.
    pub fn pointer(&self) -> String {
        let mut out = String::new();
        for seg in &self.path {
            out.push('/');
            match seg {
                Seg::Key(k) => out.push_str(&k.replace('~', "~0").replace('/', "~1")),
                Seg::Index(i) => out.push_str(&i.to_string()),
            }
        }
        out
    }

    /// Records a problem at the current path.
    pub fn error(&mut self, message: impl Into<String>, hint: Option<String>) {
        if self.problems.len() >= MAX_PROBLEMS {
            self.dropped += 1;
            return;
        }
        self.problems.push(Problem {
            path: self.pointer(),
            message: message.into(),
            hint,
        });
    }

    /// Whether as many problems were found as are shown. What follows in a
    /// list is not read any more then, as nobody would hear of it.
    pub fn is_full(&self) -> bool {
        self.dropped > 0
    }

    /// Records that something else was expected here.
    pub fn expected(&mut self, what: &str, got: &Value) {
        self.error(format!("expected {what}, found {}", describe(got)), None);
    }

    /// Runs `f` one key deeper.
    pub fn key<T>(&mut self, key: &str, f: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(Seg::Key(key.to_owned()));
        let out = f(self);
        self.path.pop();
        out
    }

    /// Goes one key or one index deeper, until `leave`.
    pub(crate) fn enter(&mut self, to: Result<&str, usize>) {
        self.path.push(match to {
            Ok(key) => Seg::Key(key.to_owned()),
            Err(index) => Seg::Index(index),
        });
    }

    /// Goes back to where `enter` was called.
    pub(crate) fn leave(&mut self) {
        self.path.pop();
    }

    /// Runs `f` one index deeper.
    pub fn index<T>(&mut self, index: usize, f: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(Seg::Index(index));
        let out = f(self);
        self.path.pop();
        out
    }

    /// Runs `f` one element deeper and refuses to go beyond the depth limit.
    pub fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= self.max_depth {
            self.error(
                format!(
                    "elements are nested more than {} levels deep",
                    self.max_depth
                ),
                None,
            );
            return None;
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    /// Whether nothing went wrong so far.
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }

    /// Ends the run and hands out the problems.
    pub fn finish(mut self) -> Vec<Problem> {
        if self.dropped > 0 {
            self.problems
                .push(Problem::new("", "more problems are not shown"));
        }
        self.problems
    }
}

/// A short description of a JSON value for error messages.
pub fn describe(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => format!("{b}"),
        Value::Number(n) => format!("the number {n}"),
        Value::String(s) => {
            let short: String = s.chars().take(40).collect();
            if short.len() < s.len() {
                format!("the text \"{short}...\"")
            } else {
                format!("the text \"{short}\"")
            }
        }
        Value::Array(_) => "an array".into(),
        Value::Object(_) => "an object".into(),
    }
}

/// The edit distance between two short words, or nothing if it is more than
/// `most`: then it ends early.
fn distance(a: &[char], b: &str, most: usize) -> Option<usize> {
    let b: Vec<char> = b.chars().take(64).collect();
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    // Three rows: two letters that changed places count as one slip, which
    // needs the row before the last.
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let change = last[j] + usize::from(ca != cb);
            row[j + 1] = change.min(row[j] + 1).min(last[j + 1] + 1);
            if i > 0 && j > 0 && *ca == b[j - 1] && a[i - 1] == *cb {
                row[j + 1] = row[j + 1].min(before[j - 1] + 1);
            }
        }
        if row.iter().chain(&last).min().is_some_and(|m| *m > most) {
            return None;
        }
        before = std::mem::replace(&mut last, row);
    }
    Some(last[b.len()]).filter(|d| *d <= most)
}

/// The option closest to `word`, if one is close enough to be meant.
pub fn closest<'s>(word: &str, options: impl IntoIterator<Item = &'s str>) -> Option<&'s str> {
    let lower = word.to_lowercase().replace(['-', ' '], "_");
    let long = lower.chars().count();
    let letters: Vec<char> = lower.chars().take(64).collect();
    options
        .into_iter()
        .filter_map(|o| {
            let most = (o.chars().count().max(long) / 3).max(1);
            Some((distance(&letters, &o.to_lowercase(), most)?, o))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

/// A hint that names the closest option, or lists the options if there are few.
pub fn suggest(word: &str, options: &[&str]) -> Option<String> {
    if let Some(c) = closest(word, options.iter().copied()) {
        return Some(format!("did you mean \"{c}\"?"));
    }
    (!options.is_empty() && options.len() <= 48).then(|| format!("one of: {}", options.join(", ")))
}

/// Named schemas collected while describing the model.
#[derive(Debug, Default)]
pub struct Defs {
    map: BTreeMap<String, Value>,
}

impl Defs {
    /// Returns a reference to the schema called `name`, building it on first
    /// use. Types that contain themselves are fine: the name is reserved
    /// before the schema is built.
    pub fn named(&mut self, name: &str, build: impl FnOnce(&mut Self) -> Value) -> Value {
        if !self.map.contains_key(name) {
            self.map.insert(name.to_owned(), Value::Null);
            let schema = build(self);
            self.map.insert(name.to_owned(), schema);
        }
        json!({ "$ref": format!("#/$defs/{name}") })
    }

    /// The collected schemas.
    pub fn into_map(self) -> Map<String, Value> {
        self.map.into_iter().collect()
    }
}

/// Adds a description to a schema.
pub fn described(schema: Value, doc: &str) -> Value {
    let doc = clean_doc(doc);
    if doc.is_empty() {
        return schema;
    }
    match schema {
        Value::Object(mut m) if !m.contains_key("$ref") => {
            m.entry("description").or_insert(json!(doc));
            Value::Object(m)
        }
        other => json!({ "description": doc, "allOf": [other] }),
    }
}

/// Joins the lines of a doc comment.
pub fn clean_doc(doc: &str) -> String {
    doc.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A type that can be read from JSON and described as a schema.
pub trait Decode: Sized {
    /// Reads the value. Problems go to `cx`; `None` means the value is unusable.
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self>;
    /// The schema of the value.
    fn schema(defs: &mut Defs) -> Value;
}

impl Decode for String {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            other => {
                cx.expected("text", other);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "string" })
    }
}

impl Decode for bool {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Bool(b) => Some(*b),
            other => {
                cx.expected("true or false", other);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "boolean" })
    }
}

impl Decode for f64 {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v.as_f64().filter(|n| n.is_finite()) {
            Some(n) => Some(n),
            None => {
                cx.expected("a number", v);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "number" })
    }
}

macro_rules! decode_int {
    ($($t:ty),*) => {$(
        impl Decode for $t {
            fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
                let n = v
                    .as_i64()
                    .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64));
                match n.and_then(|n| <$t>::try_from(n).ok()) {
                    Some(n) => Some(n),
                    None => {
                        cx.expected(
                            &format!("a whole number from {} to {}", <$t>::MIN, <$t>::MAX),
                            v,
                        );
                        None
                    }
                }
            }
            fn schema(_: &mut Defs) -> Value {
                json!({ "type": "integer", "minimum": <$t>::MIN, "maximum": <$t>::MAX })
            }
        }
    )*};
}
decode_int!(u8, u16, u32, i32, i64);

impl Decode for usize {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        u32::decode(v, cx).map(|n| n as usize)
    }
    fn schema(defs: &mut Defs) -> Value {
        u32::schema(defs)
    }
}

impl<T: Decode> Decode for Option<T> {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if v.is_null() {
            return Some(None);
        }
        T::decode(v, cx).map(Some)
    }
    fn schema(defs: &mut Defs) -> Value {
        T::schema(defs)
    }
}

impl<T: Decode> Decode for Box<T> {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        T::decode(v, cx).map(Box::new)
    }
    fn schema(defs: &mut Defs) -> Value {
        T::schema(defs)
    }
}

impl<T: Decode> Decode for Vec<T> {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Array(items) => Some(
                items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| {
                        if cx.is_full() {
                            return None;
                        }
                        cx.index(i, |cx| T::decode(item, cx))
                    })
                    .collect(),
            ),
            other => {
                cx.expected("an array", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "type": "array", "items": T::schema(defs) })
    }
}

impl<T: Decode> Decode for BTreeMap<String, T> {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Object(m) => Some(
                m.iter()
                    .filter_map(|(k, item)| {
                        cx.key(k, |cx| T::decode(item, cx)).map(|x| (k.clone(), x))
                    })
                    .collect(),
            ),
            other => {
                cx.expected("an object", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "type": "object", "additionalProperties": T::schema(defs) })
    }
}

impl Decode for Value {
    fn decode(v: &Value, _: &mut Cx) -> Option<Self> {
        Some(v.clone())
    }
    fn schema(_: &mut Defs) -> Value {
        json!({})
    }
}

/// A model type that is a JSON object with known properties.
pub trait Object: Default {
    /// The name of the type in the schema.
    const NAME: &'static str;
    /// What the type is, for the schema.
    const DOC: &'static str;
    /// The properties that must be there.
    const REQUIRED: &'static [&'static str];
    /// Sets one property. Returns whether the property is known.
    fn set(&mut self, key: &str, v: &Value, cx: &mut Cx) -> bool;
    /// Lists the names of all properties.
    fn keys(out: &mut Vec<&'static str>);
    /// Describes all properties.
    fn properties(defs: &mut Defs, out: &mut Map<String, Value>);
}

/// Reads an object from a JSON map. Keys in `skip` belong to the caller.
pub fn decode_map<T: Object>(map: &Map<String, Value>, cx: &mut Cx, skip: &[&str]) -> T {
    let mut out = T::default();
    for (given, v) in map {
        if skip.contains(&given.as_str()) {
            continue;
        }
        // "line-numbers" is the same as "line_numbers".
        let k = &if given.contains('-') {
            let norm = given.replace('-', "_");
            if map.contains_key(&norm) {
                cx.key(given, |cx| {
                    cx.error(
                        format!("\"{given}\" is there twice, also as \"{norm}\""),
                        None,
                    );
                });
                continue;
            }
            norm
        } else {
            given.clone()
        };
        let known = if v.is_null() {
            let mut keys = Vec::new();
            T::keys(&mut keys);
            keys.contains(&k.as_str())
        } else {
            cx.key(given, |cx| out.set(k, v, cx))
        };
        if !known {
            let mut keys = Vec::new();
            T::keys(&mut keys);
            cx.key(given, |cx| {
                cx.error(
                    format!("\"{given}\" is not a property of {}", article(T::NAME)),
                    suggest(k, &keys).or_else(|| {
                        crate::guide::part_of(T::NAME)
                            .map(|part| format!("see the schema of the part \"{part}\""))
                    }),
                );
            });
        }
    }
    for r in T::REQUIRED {
        let dashed = r.replace('_', "-");
        if map
            .get(*r)
            .or_else(|| map.get(&dashed))
            .is_none_or(Value::is_null)
        {
            cx.error(format!("\"{r}\" is missing"), None);
        }
    }
    out
}

fn article(name: &str) -> String {
    let lower = spaced(name);
    let an = lower.starts_with(['a', 'e', 'i', 'o', 'u']);
    format!("{} {lower}", if an { "an" } else { "a" })
}

/// `TextBox` as "text box".
fn spaced(name: &str) -> String {
    // Types that are told apart within the code have the same name outside.
    let name = ["El", "Parts", "Spec"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name);
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// Reads an object from a JSON value.
pub fn decode_object<T: Object>(v: &Value, cx: &mut Cx) -> Option<T> {
    match v {
        Value::Object(m) => cx.nested(|cx| Some(decode_map(m, cx, &[]))),
        other => {
            cx.expected(&article(T::NAME), other);
            None
        }
    }
}

/// The schema of an object type, without a tag.
pub fn object_body<T: Object>(defs: &mut Defs) -> Map<String, Value> {
    let mut props = Map::new();
    T::properties(defs, &mut props);
    let mut m = Map::new();
    let doc = clean_doc(T::DOC);
    if !doc.is_empty() {
        m.insert("description".into(), json!(doc));
    }
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), Value::Object(props));
    if !T::REQUIRED.is_empty() {
        m.insert("required".into(), json!(T::REQUIRED));
    }
    m.insert("additionalProperties".into(), json!(false));
    m
}

/// The schema of an object type, registered under its name.
pub fn object_schema<T: Object>(defs: &mut Defs) -> Value {
    defs.named(T::NAME, |defs| Value::Object(object_body::<T>(defs)))
}

/// Declares an object type: the struct, its decoder and its schema.
///
/// A field may carry a default after `=`. `flatten(field: Type)` takes the
/// properties of another object type into this one. `required(a, b)` names
/// properties that must be present.
macro_rules! object {
    (
        $(#[doc = $doc:literal])*
        pub struct $name:ident {
            $(
                $(#[doc = $fdoc:literal])*
                pub $field:ident : $ty:ty $(= $default:expr)?,
            )*
        }
        $(flatten($($flat:ident : $flat_ty:ty),+))?
        $(required($($req:ident),+))?
    ) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $(
                $(#[doc = $fdoc])*
                pub $field: $ty,
            )*
            $($(
                /// Properties shared with other elements.
                pub $flat: $flat_ty,
            )+)?
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    $($field: object!(@default $($default)?),)*
                    $($($flat: Default::default(),)+)?
                }
            }
        }

        impl $crate::decode::Object for $name {
            const NAME: &'static str = stringify!($name);
            const DOC: &'static str = concat!($($doc, "\n"),*);
            const REQUIRED: &'static [&'static str] = &[$($(stringify!($req)),+)?];

            fn set(
                &mut self,
                key: &str,
                v: &serde_json::Value,
                cx: &mut $crate::decode::Cx,
            ) -> bool {
                match key {
                    $(stringify!($field) => {
                        if let Some(x) = <$ty as $crate::decode::Decode>::decode(v, cx) {
                            self.$field = x;
                        }
                        true
                    })*
                    _ => {
                        $($(
                            if <$flat_ty as $crate::decode::Object>::set(&mut self.$flat, key, v, cx) {
                                return true;
                            }
                        )+)?
                        false
                    }
                }
            }

            fn keys(out: &mut Vec<&'static str>) {
                $(out.push(stringify!($field));)*
                $($(<$flat_ty as $crate::decode::Object>::keys(out);)+)?
            }

            fn properties(
                defs: &mut $crate::decode::Defs,
                out: &mut serde_json::Map<String, serde_json::Value>,
            ) {
                $(out.insert(
                    stringify!($field).to_owned(),
                    $crate::decode::described(
                        <$ty as $crate::decode::Decode>::schema(defs),
                        concat!($($fdoc, "\n"),*),
                    ),
                );)*
                $($(<$flat_ty as $crate::decode::Object>::properties(defs, out);)+)?
            }
        }

        impl $crate::decode::Decode for $name {
            fn decode(v: &serde_json::Value, cx: &mut $crate::decode::Cx) -> Option<Self> {
                $crate::decode::decode_object(v, cx)
            }
            fn schema(defs: &mut $crate::decode::Defs) -> serde_json::Value {
                $crate::decode::object_schema::<Self>(defs)
            }
        }
    };
    (@default) => { Default::default() };
    (@default $e:expr) => { $e };
}
pub(crate) use object;

/// Declares a type that is one of a few words. The first is the default.
macro_rules! words {
    (
        $(#[doc = $doc:literal])*
        pub enum $name:ident {
            $(#[doc = $fdoc:literal])* $first:ident = $fword:literal
            $(, $(#[doc = $vdoc:literal])* $variant:ident = $word:literal)* $(,)?
        }
    ) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum $name {
            $(#[doc = $fdoc])*
            #[default]
            $first,
            $($(#[doc = $vdoc])* $variant,)*
        }

        impl $name {
            /// All words.
            pub const WORDS: &'static [&'static str] = &[$fword $(, $word)*];

            /// The word in JSON.
            pub fn as_str(self) -> &'static str {
                match self { Self::$first => $fword, $(Self::$variant => $word,)* }
            }

            /// The value for a word.
            pub fn parse(s: &str) -> Option<Self> {
                match s { $fword => Some(Self::$first), $($word => Some(Self::$variant),)* _ => None }
            }
        }

        impl $crate::decode::Decode for $name {
            fn decode(v: &serde_json::Value, cx: &mut $crate::decode::Cx) -> Option<Self> {
                let Some(s) = v.as_str() else {
                    cx.expected(&format!("one of: {}", Self::WORDS.join(", ")), v);
                    return None;
                };
                let norm = s.trim().to_lowercase().replace(['-', ' '], "_");
                match Self::parse(&norm) {
                    Some(x) => Some(x),
                    None => {
                        cx.error(
                            format!("\"{s}\" is not known here"),
                            $crate::decode::suggest(s, Self::WORDS),
                        );
                        None
                    }
                }
            }
            fn schema(_: &mut $crate::decode::Defs) -> serde_json::Value {
                serde_json::json!({
                    "description": $crate::decode::clean_doc(concat!($($doc, "\n"),*)),
                    "enum": Self::WORDS
                })
            }
        }
    };
}
pub(crate) use words;

#[cfg(test)]
mod tests {
    use super::*;

    words! {
        /// A direction.
        pub enum Way { Up = "up", Down = "down", LeftToRight = "left_to_right" }
    }

    object! {
        /// A thing for tests.
        pub struct Thing {
            /// Its name.
            pub name: String,
            /// How many.
            pub count: u8 = 3,
            /// Which way.
            pub way: Way,
            /// More things.
            pub inner: Vec<Thing>,
        }
        required(name)
    }

    fn read(v: Value) -> (Option<Thing>, Vec<Problem>) {
        let mut cx = Cx::new(4);
        let t = Thing::decode(&v, &mut cx);
        (t, cx.finish())
    }

    #[test]
    fn objects_decode_with_defaults() {
        let (t, problems) = read(
            json!({ "name": "a", "way": "Left-To-Right", "inner": [{ "name": "b", "count": 9 }] }),
        );
        assert!(problems.is_empty(), "{problems:?}");
        let t = t.unwrap();
        assert_eq!(
            (t.name.as_str(), t.count, t.way),
            ("a", 3, Way::LeftToRight)
        );
        assert_eq!(t.way.as_str(), "left_to_right");
        assert_eq!(t.inner[0].count, 9);
    }

    #[test]
    fn every_problem_is_reported_with_its_path() {
        let (_, problems) = read(
            json!({ "nam": "a", "count": 300, "way": "dwn", "inner": [{ "name": 1, "x": 2 }] }),
        );
        let text: Vec<String> = problems.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            [
                "/count: expected a whole number from 0 to 255, found the number 300",
                "/inner/0/x: \"x\" is not a property of a thing (one of: name, count, way, inner)",
                "/nam: \"nam\" is not a property of a thing (did you mean \"name\"?)",
                "/way: \"dwn\" is not known here (did you mean \"down\"?)",
                ": \"name\" is missing"
                    .replace(": ", "(presentation): ")
                    .as_str(),
            ]
        );
    }

    #[test]
    fn close_words_are_suggested() {
        let distance = |a: &str, b, most| distance(&a.chars().collect::<Vec<_>>(), b, most);
        assert_eq!(distance("titel", "title", 1), Some(1));
        assert_eq!(distance("titel", "title", 0), None);
        assert_eq!(distance("kitten", "sitting", 3), Some(3));
        assert_eq!(distance("kitten", "sitting", 2), None);
        assert_eq!(distance("", "abc", 3), Some(3));
        assert_eq!(
            closest("titel", ["subtitle", "title", "table"]),
            Some("title")
        );
        assert_eq!(closest("zebra", ["title", "table"]), None);
    }

    #[test]
    fn depth_is_limited() {
        let mut v = json!({ "name": "leaf" });
        for _ in 0..10 {
            v = json!({ "name": "n", "inner": [v] });
        }
        let (_, problems) = read(v);
        assert!(
            problems
                .iter()
                .any(|p| p.message.contains("nested more than 4"))
        );
    }

    #[test]
    fn problems_are_capped() {
        let many: Vec<Value> = (0..300).map(|_| json!({ "bad": 1, "name": "x" })).collect();
        let (_, problems) = read(json!({ "name": "a", "inner": many }));
        assert_eq!(problems.len(), MAX_PROBLEMS + 1);
        assert!(problems.last().unwrap().message.contains("more problems"));
    }

    #[test]
    fn the_schema_names_types_and_properties() {
        let mut defs = Defs::default();
        let root = Thing::schema(&mut defs);
        assert_eq!(root, json!({ "$ref": "#/$defs/Thing" }));
        let map = defs.into_map();
        let thing = &map["Thing"];
        assert_eq!(thing["required"], json!(["name"]));
        assert_eq!(thing["properties"]["count"]["description"], "How many.");
        assert_eq!(
            thing["properties"]["way"]["enum"],
            json!(["up", "down", "left_to_right"])
        );
        assert_eq!(
            thing["properties"]["inner"]["items"],
            json!({ "$ref": "#/$defs/Thing" })
        );
        assert_eq!(thing["additionalProperties"], json!(false));
    }
}
