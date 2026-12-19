//! Data is filled into a document before the document is checked: the
//! slides are written once, the data changes.
//!
//! The words are those of Medu, from which this part comes, so that a
//! description with data reads the same for a PDF and for a presentation.
//!
//! This is deliberately not a programming language. There are values looked
//! up by path, a little arithmetic and comparison, a few functions over
//! lists, formats, repetition over a list, a condition and named components.
//! Nothing loops on its own, nothing recurses, and all work is counted
//! against a budget, so that filling cannot run away.
//!
//! Data is never searched for placeholders: what a value contains is put into the
//! document as it is.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::decode::{Problem, suggest};
use crate::format::{Date, Decimal, Locale};

/// Bounds on what filling in data may cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillLimits {
    /// The most values the filled document may consist of.
    pub max_nodes: usize,
    /// The most bytes of text the filled document may hold.
    pub max_bytes: usize,
    /// The most steps spent on looking up and calculating.
    pub max_work: usize,
}

impl Default for FillLimits {
    fn default() -> Self {
        Self {
            max_nodes: 2_000_000,
            max_bytes: 64 * 1024 * 1024,
            max_work: 50_000_000,
        }
    }
}

/// A value of the data within a formula, held together by braces: a number
/// or a letter as it is, anything else as text. Its signs do not count as
/// notation.
fn as_tex(text: &str, at: &TexPlace) -> Result<String, Fail> {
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
                return Err(Fail::Other(format!(
                    "\"{odd}\" cannot stand in the name of a colour or in a length of a formula"
                )));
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

/// Whether a text is one placeholder and nothing else.
fn is_lone(s: &str) -> bool {
    s.trim()
        .strip_prefix("{{")
        .and_then(|r| r.strip_suffix("}}"))
        .is_some_and(|inner| !inner.contains("{{") && !inner.contains("}}"))
}

/// The longest expression, in bytes.
const MAX_EXPR_BYTES: usize = 1000;
/// How deep an expression may be nested.
const MAX_EXPR_DEPTH: usize = 32;
/// How deep components and document structure may be nested together.
const MAX_DEPTH: usize = 160;
/// How deep components may use components.
const MAX_COMPONENT_DEPTH: usize = 8;

// ---------------------------------------------------------------- values

#[derive(Debug, Clone)]
enum Val<'a> {
    Null,
    Bool(bool),
    Num(Decimal),
    Str(Cow<'a, str>),
    /// A list or an object.
    Json(Cow<'a, Value>),
}

impl<'a> Val<'a> {
    fn from_json(v: &'a Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            // A number too large to calculate with stays what it is.
            Value::Number(n) => number_of(n).map_or(Self::Json(Cow::Borrowed(v)), Self::Num),
            Value::String(s) => Self::Str(Cow::Borrowed(s)),
            other => Self::Json(Cow::Borrowed(other)),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Num(n) => !n.is_zero(),
            Self::Str(s) => !s.is_empty(),
            Self::Json(v) => match v.as_ref() {
                Value::Array(a) => !a.is_empty(),
                Value::Object(o) => !o.is_empty(),
                _ => true,
            },
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Null => "nothing",
            Self::Bool(_) => "true or false",
            Self::Num(_) => "a number",
            Self::Str(_) => "text",
            Self::Json(v) if v.is_array() => "a list",
            Self::Json(v) if v.is_number() => "a number too large to calculate with",
            Self::Json(_) => "an object",
        }
    }

    fn number(&self) -> Result<Decimal, String> {
        match self {
            Self::Num(n) => Ok(*n),
            Self::Str(s) => {
                Decimal::parse(s).ok_or_else(|| format!("\"{}\" is not a number", clip(s)))
            }
            other => Err(format!("expected a number, found {}", other.kind())),
        }
    }

    fn into_json(self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(b),
            Self::Num(n) => json_number(n),
            Self::Str(s) => Value::String(s.into_owned()),
            Self::Json(v) => v.into_owned(),
        }
    }

    /// The value on its own, no longer part of what it was found in.
    fn detached(self) -> Val<'static> {
        match self {
            Self::Null => Val::Null,
            Self::Bool(b) => Val::Bool(b),
            Self::Num(n) => Val::Num(n),
            Self::Str(s) => Val::Str(Cow::Owned(s.into_owned())),
            Self::Json(v) => Val::Json(Cow::Owned(v.into_owned())),
        }
    }

    /// What copying the value costs.
    fn cost(&self) -> usize {
        match self {
            Self::Str(s) => 1 + s.len(),
            Self::Json(v) => weight(v),
            _ => 1,
        }
    }
}

/// How much there is to a value: its values, and the bytes of its texts
/// and names.
fn weight(v: &Value) -> usize {
    let mut total = 0usize;
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        total = total.saturating_add(1);
        match v {
            Value::String(s) => total = total.saturating_add(s.len()),
            Value::Array(a) => stack.extend(a),
            Value::Object(o) => {
                for (k, v) in o {
                    total = total.saturating_add(k.len());
                    stack.push(v);
                }
            }
            _ => {}
        }
    }
    total
}

/// Whether a value holds an object anywhere.
fn holds_object(v: &Value) -> bool {
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(_) => return true,
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    false
}

/// The entries of a list.
fn list_of<'v>(v: &'v Val) -> Option<&'v [Value]> {
    match v {
        Val::Json(j) => j.as_array().map(Vec::as_slice),
        _ => None,
    }
}

/// What a repetition, a condition or the use of a component costs, and
/// what every round of a repetition costs, measured in steps of
/// calculating: about what they take in time.
const DIRECTIVE_COST: usize = 20;
const ROUND_COST: usize = 20;
/// What using a component costs on top.
const COMPONENT_COST: usize = 30;
/// What reading an expression costs, and one more for every few bytes.
const READING_COST: usize = 8;

/// The longest text an expression may build.
const MAX_TEXT: usize = 1024 * 1024;

fn number_of(n: &serde_json::Number) -> Option<Decimal> {
    if let Some(i) = n.as_i64() {
        Some(Decimal::from_int(i))
    } else {
        Decimal::from_f64(n.as_f64()?).ok()
    }
}

fn json_number(n: Decimal) -> Value {
    let text = n.to_string();
    if let Ok(i) = text.parse::<i64>() {
        return Value::from(i);
    }
    serde_json::Number::from_f64(n.to_f64()).map_or(Value::Null, Value::Number)
}

fn clip(s: &str) -> String {
    if s.chars().count() > 40 {
        let cut: String = s.chars().take(40).collect();
        format!("{cut}...")
    } else {
        s.to_owned()
    }
}

// ----------------------------------------------------------- expressions

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(Decimal),
    Str(String),
    Ident(String),
    Op(&'static str),
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            // A point belongs to the number only if a digit follows, and
            // not in a path: `m.1.0` is entry 0 of entry 1.
            let in_path = matches!(out.last(), Some(Tok::Op(".")));
            if !in_path && i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = chars[start..i].iter().collect();
            let n = Decimal::parse(&text).ok_or_else(|| format!("\"{text}\" is not a number"))?;
            out.push(Tok::Num(n));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
        } else if c == '\'' || c == '"' {
            let mut text = String::new();
            i += 1;
            loop {
                match chars.get(i) {
                    None => return Err("a text in quotes is not closed".into()),
                    Some(&q) if q == c => break,
                    Some('\\') if i + 1 < chars.len() => {
                        text.push(chars[i + 1]);
                        i += 2;
                    }
                    Some(&other) => {
                        text.push(other);
                        i += 1;
                    }
                }
            }
            i += 1;
            out.push(Tok::Str(text));
        } else {
            let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let op = match two.as_str() {
                "==" => "==",
                "!=" => "!=",
                "<=" => "<=",
                ">=" => ">=",
                _ => match c {
                    '+' => "+",
                    '-' => "-",
                    '*' => "*",
                    '/' => "/",
                    '<' => "<",
                    '>' => ">",
                    '(' => "(",
                    ')' => ")",
                    ',' => ",",
                    '.' => ".",
                    '|' => "|",
                    ':' => ":",
                    _ => return Err(format!("\"{c}\" has no meaning here")),
                },
            };
            i += op.len();
            out.push(Tok::Op(op));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum Seg {
    Key(String),
    Index(usize),
    All,
}

#[derive(Debug, Clone)]
enum Expr {
    Num(Decimal),
    Str(String),
    Bool(bool),
    Null,
    Path(Vec<Seg>),
    Call(String, Vec<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
}

/// A format applied to a value: `| currency:EUR`.
#[derive(Debug, Clone)]
struct Filter {
    name: String,
    args: Vec<Tok>,
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, op: &str) -> bool {
        if self.peek() == Some(&Tok::Op(match_op(op))) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_word(&mut self, word: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Ident(w)) if w == word) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.depth >= MAX_EXPR_DEPTH {
            return Err("the expression is nested too deeply".into());
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.eat_word("or") {
            left = Expr::Binary("or", Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.not()?;
        while self.eat_word("and") {
            left = Expr::Binary("and", Box::new(left), Box::new(self.not()?));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, String> {
        if self.eat_word("not") {
            return self.nested(|p| Ok(Expr::Not(Box::new(p.not()?))));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let left = self.sum()?;
        for op in ["==", "!=", "<=", ">=", "<", ">"] {
            if self.eat(op) {
                return Ok(Expr::Binary(
                    match_op(op),
                    Box::new(left),
                    Box::new(self.sum()?),
                ));
            }
        }
        Ok(left)
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut left = self.product()?;
        loop {
            let op = if self.eat("+") {
                "+"
            } else if self.eat("-") {
                "-"
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let op = if self.eat("*") {
                "*"
            } else if self.eat("/") {
                "/"
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return self.nested(|p| Ok(Expr::Neg(Box::new(p.unary()?))));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let tok = self.peek().cloned();
        self.pos += 1;
        match tok {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Op("(")) => {
                let inner = self.nested(Self::or)?;
                if !self.eat(")") {
                    return Err("a bracket is not closed".into());
                }
                Ok(inner)
            }
            Some(Tok::Ident(word)) => match word.as_str() {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" => Ok(Expr::Null),
                _ if self.eat("(") => {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.nested(Self::or)?);
                            if self.eat(")") {
                                break;
                            }
                            if !self.eat(",") {
                                return Err(format!("the arguments of {word}() are not closed"));
                            }
                            if args.len() > 8 {
                                return Err(format!("{word}() has too many arguments"));
                            }
                        }
                    }
                    Ok(Expr::Call(word, args))
                }
                _ => {
                    let mut segs = vec![Seg::Key(word)];
                    while self.eat(".") {
                        let tok = self.peek().cloned();
                        self.pos += 1;
                        match tok {
                            Some(Tok::Ident(key)) => segs.push(Seg::Key(key)),
                            Some(Tok::Op("*")) => segs.push(Seg::All),
                            Some(Tok::Num(n)) => {
                                let index = n
                                    .to_string()
                                    .parse::<usize>()
                                    .map_err(|_| "a position in a list is a whole number")?;
                                segs.push(Seg::Index(index));
                            }
                            _ => return Err("a name is missing after \".\"".into()),
                        }
                        if segs.len() > 32 {
                            return Err("the path is too long".into());
                        }
                    }
                    Ok(Expr::Path(segs))
                }
            },
            Some(Tok::Op(op)) => Err(format!("\"{op}\" is not expected here")),
            None => Err("the expression ends too early".into()),
        }
    }

    fn filters(&mut self) -> Result<Vec<Filter>, String> {
        let mut out = Vec::new();
        while self.eat("|") {
            let name = match self.peek().cloned() {
                Some(Tok::Ident(name)) => name,
                _ => return Err("the name of a format is missing after \"|\"".into()),
            };
            self.pos += 1;
            let mut args = Vec::new();
            while self.eat(":") {
                match self.peek().cloned() {
                    Some(tok @ (Tok::Num(_) | Tok::Str(_) | Tok::Ident(_))) => {
                        self.pos += 1;
                        args.push(tok);
                    }
                    _ => return Err(format!("a value is missing after \"{name}:\"")),
                }
            }
            if out.len() >= 8 {
                return Err("too many formats in a row".into());
            }
            out.push(Filter { name, args });
        }
        Ok(out)
    }
}

/// Gives an operator its `'static` spelling.
fn match_op(op: &str) -> &'static str {
    const OPS: [&str; 16] = [
        "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "(", ")", ",", ".", "|", ":",
    ];
    OPS.iter().copied().find(|o| *o == op).unwrap_or("")
}

fn parse(src: &str) -> Result<(Expr, Vec<Filter>), String> {
    if src.len() > MAX_EXPR_BYTES {
        return Err(format!(
            "the expression is longer than {MAX_EXPR_BYTES} bytes"
        ));
    }
    let toks = tokenize(src)?;
    if toks.is_empty() {
        return Err("the expression is empty".into());
    }
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    let expr = p.or()?;
    let filters = p.filters()?;
    match p.peek() {
        None => Ok((expr, filters)),
        Some(Tok::Ident(w)) => Err(format!("\"{w}\" is not expected here")),
        Some(Tok::Op(o)) => Err(format!("\"{o}\" is not expected here")),
        Some(_) => Err("a value is not expected here".into()),
    }
}

// -------------------------------------------------------------- expander

/// Why a value could not be found: told apart from other errors because a
/// default may stand in for it.
enum Fail {
    Missing(String, Option<String>),
    Other(String),
    /// A limit was reached; that is reported already.
    Stopped,
}

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Self::Other(s)
    }
}

/// A value with a name: a loop variable, a counter, a calculated value or
/// a parameter of a component.
struct Held<'a> {
    name: String,
    value: Cow<'a, Value>,
    /// Whether the author of the document wrote it, so that it may be put
    /// into the document as it is, objects and all. What comes from the
    /// data may not: data is values, not parts of a presentation.
    written: bool,
}

/// Where a path starts.
enum Root<'a> {
    Data(&'a Value),
    Held(usize),
}

struct Expander<'a> {
    data: &'a Value,
    components: Option<&'a Map<String, Value>>,
    locale: Locale,
    limits: &'a FillLimits,
    scope: Vec<Held<'a>>,
    /// Where the innermost component's variables begin: outer loop
    /// variables are not visible inside a component.
    scope_floor: usize,
    /// Above zero while the parameters of a component are filled: there a
    /// placeholder may hand on an object of the data.
    handing: usize,
    /// How many objects of the data were handed on.
    handed: usize,
    /// Whether the text that is read next is a formula.
    formula: bool,
    /// Above zero while a value that is missing is no problem.
    quiet: usize,
    using: Vec<String>,
    nodes: usize,
    bytes: usize,
    work: usize,
    depth: usize,
    path: Vec<String>,
    problems: Vec<Problem>,
    stopped: bool,
}

impl<'a> Expander<'a> {
    fn new(
        data: &'a Value,
        components: Option<&'a Map<String, Value>>,
        locale: Locale,
        limits: &'a FillLimits,
    ) -> Self {
        Self {
            data,
            components,
            locale,
            limits,
            scope: Vec::new(),
            scope_floor: 0,
            handing: 0,
            handed: 0,
            formula: false,
            quiet: 0,
            using: Vec::new(),
            nodes: 0,
            bytes: 0,
            work: 0,
            depth: 0,
            path: Vec::new(),
            problems: Vec::new(),
            stopped: false,
        }
    }

    fn error(&mut self, message: impl Into<String>, hint: Option<String>) {
        if self.problems.len() < 100 {
            self.problems.push(Problem {
                path: self.pointer(),
                message: message.into(),
                hint,
            });
        }
    }

    fn pointer(&self) -> String {
        let mut out = String::new();
        for part in &self.path {
            out.push('/');
            out.push_str(&part.replace('~', "~0").replace('/', "~1"));
        }
        out
    }

    fn at<T>(&mut self, key: &str, f: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(key.to_owned());
        let out = f(self);
        self.path.pop();
        out
    }

    fn stop(&mut self, message: String) {
        if !self.stopped {
            self.stopped = true;
            self.error(message, None);
        }
    }

    fn spend(&mut self, steps: usize) -> Result<(), Fail> {
        self.work = self.work.saturating_add(steps);
        if self.work > self.limits.max_work {
            self.stop("filling in the data needs too much calculation".into());
            return Err(Fail::Stopped);
        }
        Ok(())
    }

    /// Stops the work when the filled document has grown beyond its limits.
    fn check_size(&mut self) {
        if self.nodes > self.limits.max_nodes {
            self.stop(format!(
                "the filled document has more than {} values",
                self.limits.max_nodes
            ));
        } else if self.bytes > self.limits.max_bytes {
            self.stop(format!(
                "the filled document holds more than {} bytes of text",
                self.limits.max_bytes
            ));
        }
    }

    /// Counts a value of the result against the budget.
    fn count(&mut self, v: &Value) {
        let mut stack = vec![v];
        while let Some(v) = stack.pop() {
            self.nodes = self.nodes.saturating_add(1);
            match v {
                Value::String(s) => self.bytes = self.bytes.saturating_add(s.len()),
                Value::Array(a) => stack.extend(a),
                Value::Object(o) => {
                    for (k, v) in o {
                        self.bytes = self.bytes.saturating_add(k.len());
                        stack.push(v);
                    }
                }
                _ => {}
            }
            self.check_size();
            if self.stopped {
                return;
            }
        }
    }

    // ---- looking up

    fn root(&self, name: &str) -> Option<Root<'a>> {
        for (i, held) in self.scope.iter().enumerate().skip(self.scope_floor).rev() {
            if held.name == name {
                return Some(match &held.value {
                    Cow::Borrowed(v) => Root::Data(v),
                    Cow::Owned(_) => Root::Held(i),
                });
            }
        }
        self.data.get(name).map(Root::Data)
    }

    /// Whether an expression is nothing but a path to something the author
    /// of the document wrote.
    fn written(&self, expr: &Expr) -> bool {
        let Expr::Path(segs) = expr else { return false };
        let Some(Seg::Key(name)) = segs.first() else {
            return false;
        };
        self.scope[self.scope_floor..]
            .iter()
            .rev()
            .find(|held| held.name == *name)
            .is_some_and(|held| held.written)
    }

    /// Whether a hint for a value that is missing would be read: not where
    /// a missing value just counts as false or has a default, and not once
    /// the list of problems is full.
    fn hints(&self) -> bool {
        self.quiet == 0 && self.problems.len() < 100
    }

    fn known_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.scope[self.scope_floor..]
            .iter()
            .map(|held| held.name.as_str())
            .collect();
        if let Value::Object(o) = self.data {
            names.extend(o.keys().map(String::as_str));
        }
        names
    }

    fn lookup(&mut self, segs: &[Seg]) -> Result<Val<'a>, Fail> {
        let Some(Seg::Key(first)) = segs.first() else {
            return Err(Fail::Other("a path starts with a name".into()));
        };
        let Some(start) = self.root(first) else {
            // Looking for a name that is close costs as much as there are
            // names, and is only done where it will be read.
            let hint = if self.hints() {
                let known = self.known_names().len();
                self.spend(known)?;
                suggest(first, &self.known_names())
            } else {
                None
            };
            return Err(Fail::Missing(
                format!("there is no value named \"{first}\""),
                hint,
            ));
        };
        self.spend(segs.len())?;
        match start {
            Root::Data(v) => self.walk(v, &segs[1..], first),
            Root::Held(i) => {
                // A value that was itself calculated: the part that is
                // meant is copied out, and copying costs what it weighs.
                let held = std::mem::replace(&mut self.scope[i].value, Cow::Owned(Value::Null));
                let found = self.walk(&held, &segs[1..], first).and_then(|leaf| {
                    self.spend(leaf.cost())?;
                    Ok(leaf.detached())
                });
                self.scope[i].value = held;
                found
            }
        }
    }

    fn walk<'v>(&mut self, mut v: &'v Value, segs: &[Seg], name: &str) -> Result<Val<'v>, Fail> {
        for (i, seg) in segs.iter().enumerate() {
            match (seg, v) {
                (Seg::Key(key), Value::Object(o)) => match o.get(key) {
                    Some(next) => v = next,
                    None => {
                        let hint = if self.hints() {
                            self.spend(o.len())?;
                            let keys: Vec<&str> = o.keys().map(String::as_str).collect();
                            suggest(key, &keys)
                        } else {
                            None
                        };
                        return Err(Fail::Missing(format!("\"{name}\" has no \"{key}\""), hint));
                    }
                },
                (Seg::Index(index), Value::Array(a)) => match a.get(*index) {
                    Some(next) => v = next,
                    None => {
                        return Err(Fail::Missing(
                            format!(
                                "\"{name}\" has {} entries; there is no entry {index}",
                                a.len()
                            ),
                            Some("the first entry is 0".into()),
                        ));
                    }
                },
                (Seg::All, Value::Array(a)) => {
                    self.spend(a.len())?;
                    let rest = &segs[i + 1..];
                    let mut out = Vec::with_capacity(a.len().min(1024));
                    for item in a {
                        let part = self.walk(item, rest, name)?;
                        self.spend(part.cost())?;
                        out.push(part.into_json());
                    }
                    return Ok(Val::Json(Cow::Owned(Value::Array(out))));
                }
                (Seg::All, _) => {
                    return Err(Fail::Other(format!(
                        "\"*\" stands for every entry of a list, but this part of \"{name}\" is not a list"
                    )));
                }
                (Seg::Key(key), _) => {
                    return Err(Fail::Missing(
                        format!("\"{name}\" has no \"{key}\": that part is not an object"),
                        None,
                    ));
                }
                (Seg::Index(_), _) => {
                    return Err(Fail::Missing(
                        format!("that part of \"{name}\" is not a list"),
                        None,
                    ));
                }
            }
        }
        Ok(Val::from_json(v))
    }

    // ---- calculating

    fn eval(&mut self, expr: &Expr) -> Result<Val<'a>, Fail> {
        self.spend(1)?;
        Ok(match expr {
            Expr::Num(n) => Val::Num(*n),
            Expr::Str(s) => Val::Str(Cow::Owned(s.clone())),
            Expr::Bool(b) => Val::Bool(*b),
            Expr::Null => Val::Null,
            Expr::Path(segs) => self.lookup(segs)?,
            Expr::Not(inner) => Val::Bool(!self.truth(inner)?),
            Expr::Neg(inner) => Val::Num(self.eval(inner)?.number()?.negated()),
            Expr::Binary(..) => self.chain(expr)?,
            Expr::Call(name, args) => self.call(name, args)?,
        })
    }

    /// Calculates `a + b + c` and the like. Such a chain is read as
    /// `(a + b) + c`, the chain before on the left; it is gone along from
    /// left to right, not into, so that a long one needs no deep stack.
    fn chain(&mut self, expr: &Expr) -> Result<Val<'a>, Fail> {
        let mut steps: Vec<(&'static str, &Expr)> = Vec::new();
        let mut first = expr;
        while let Expr::Binary(op, left, right) = first {
            steps.push((op, right));
            first = left;
        }
        self.spend(steps.len())?;
        // Under "and" and "or" a value that is missing is no problem.
        let logical = steps.iter().any(|(op, _)| matches!(*op, "and" | "or"));
        self.quiet += usize::from(logical);
        let mut left = self.eval(first);
        self.quiet -= usize::from(logical);
        while let Some((op, right)) = steps.pop() {
            left = match op {
                "and" | "or" => {
                    // A value that does not exist is false.
                    let truth = match left {
                        Ok(v) => v.truthy(),
                        Err(Fail::Missing(..)) => false,
                        Err(other) => return Err(other),
                    };
                    if truth == (op == "or") {
                        Ok(Val::Bool(truth))
                    } else {
                        Ok(Val::Bool(self.truth(right)?))
                    }
                }
                _ => match left {
                    Ok(left) => self.binary(op, left, right),
                    Err(fail) => Err(fail),
                },
            };
        }
        left
    }

    /// One step of a chain: the value so far, a sign and what follows it.
    fn binary(&mut self, op: &str, left: Val<'a>, right: &Expr) -> Result<Val<'a>, Fail> {
        let right = self.eval(right)?;
        match op {
            "+" | "-" | "*" | "/" => {
                // Text can be joined with "+".
                if op == "+"
                    && let (Val::Str(x), Val::Str(y)) = (&left, &right)
                {
                    let size = x.len() + y.len();
                    if size > MAX_TEXT {
                        return Err(Fail::Other("the text gets longer than 1 MB".into()));
                    }
                    self.spend(size)?;
                    return Ok(Val::Str(Cow::Owned(format!("{x}{y}"))));
                }
                self.arithmetic(op, &left, &right)
            }
            _ => Ok(Val::Bool(compare(op, &left, &right)?)),
        }
    }

    /// Calculates with two numbers, or entry by entry with lists: a list
    /// and a number, or two lists of the same length.
    fn arithmetic(&mut self, op: &str, left: &Val, right: &Val) -> Result<Val<'a>, Fail> {
        let one = |x: Decimal, y: Decimal| -> Result<Decimal, Fail> {
            match op {
                "+" => x.plus(y),
                "-" => x.minus(y),
                "*" => x.times(y),
                _ => x.over(y),
            }
            .map_err(|e| Fail::Other(e.to_string()))
        };
        let entry = |v: &Value| -> Result<Decimal, Fail> { Ok(Val::from_json(v).number()?) };
        let out = match (list_of(left), list_of(right)) {
            (None, None) => return Ok(Val::Num(one(left.number()?, right.number()?)?)),
            (Some(xs), None) => {
                self.spend(xs.len())?;
                let y = right.number()?;
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(json_number(one(entry(x)?, y)?));
                }
                out
            }
            (None, Some(ys)) => {
                self.spend(ys.len())?;
                let x = left.number()?;
                let mut out = Vec::with_capacity(ys.len());
                for y in ys {
                    out.push(json_number(one(x, entry(y)?)?));
                }
                out
            }
            (Some(xs), Some(ys)) => {
                if xs.len() != ys.len() {
                    return Err(Fail::Other(format!(
                        "the lists have {} and {} entries; they must be equally long",
                        xs.len(),
                        ys.len()
                    )));
                }
                self.spend(xs.len())?;
                let mut out = Vec::with_capacity(xs.len());
                for (x, y) in xs.iter().zip(ys) {
                    out.push(json_number(one(entry(x)?, entry(y)?)?));
                }
                out
            }
        };
        Ok(Val::Json(Cow::Owned(Value::Array(out))))
    }

    /// The truth of an expression; a value that does not exist is false.
    fn truth(&mut self, expr: &Expr) -> Result<bool, Fail> {
        self.quiet += 1;
        let found = self.eval(expr);
        self.quiet -= 1;
        match found {
            Ok(v) => Ok(v.truthy()),
            Err(Fail::Missing(..)) => Ok(false),
            Err(other) => Err(other),
        }
    }

    fn numbers(&mut self, name: &str, args: &[Expr]) -> Result<Vec<Decimal>, Fail> {
        let mut out = Vec::new();
        for arg in args {
            match self.eval(arg)? {
                Val::Json(list) => match list.as_ref() {
                    Value::Array(items) => {
                        self.spend(items.len())?;
                        for item in items {
                            // Entries without a value do not count.
                            if !item.is_null() {
                                out.push(Val::from_json(item).number()?);
                            }
                        }
                    }
                    _ => {
                        return Err(Fail::Other(format!(
                            "{name}() needs numbers or a list of numbers"
                        )));
                    }
                },
                Val::Null => {}
                other => out.push(other.number()?),
            }
        }
        Ok(out)
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Result<Val<'a>, Fail> {
        let math = |e: crate::format::MathError| Fail::Other(e.to_string());
        match name {
            "sum" | "avg" | "min" | "max" => {
                let numbers = self.numbers(name, args)?;
                let mut acc: Option<Decimal> = None;
                for n in &numbers {
                    acc = Some(match (name, acc) {
                        (_, None) => *n,
                        ("sum" | "avg", Some(a)) => a.plus(*n).map_err(math)?,
                        ("min", Some(a)) => {
                            if n.cmp_value(&a) == Some(std::cmp::Ordering::Less) {
                                *n
                            } else {
                                a
                            }
                        }
                        (_, Some(a)) => {
                            if n.cmp_value(&a) == Some(std::cmp::Ordering::Greater) {
                                *n
                            } else {
                                a
                            }
                        }
                    });
                }
                Ok(match (name, acc) {
                    ("sum", None) => Val::Num(Decimal::ZERO),
                    (_, None) => Val::Null,
                    ("avg", Some(total)) => {
                        let count = Decimal::from_int(i64::try_from(numbers.len()).unwrap_or(1));
                        Val::Num(total.over(count).map_err(math)?)
                    }
                    (_, Some(v)) => Val::Num(v),
                })
            }
            "count" => {
                let [arg] = args else {
                    return Err(Fail::Other("count() takes one list".into()));
                };
                self.quiet += 1;
                let counted = self.eval(arg);
                self.quiet -= 1;
                let n = match counted {
                    Ok(Val::Json(v)) => match v.as_ref() {
                        Value::Array(a) => a.len(),
                        Value::Object(o) => o.len(),
                        _ => 0,
                    },
                    Ok(Val::Str(s)) => {
                        self.spend(s.len())?;
                        s.chars().count()
                    }
                    Ok(Val::Null) | Err(Fail::Missing(..)) => 0,
                    Ok(other) => {
                        return Err(Fail::Other(format!(
                            "count() needs a list, found {}",
                            other.kind()
                        )));
                    }
                    Err(e) => return Err(e),
                };
                Ok(Val::Num(Decimal::from_int(
                    i64::try_from(n).unwrap_or(i64::MAX),
                )))
            }
            "round" => {
                let (value, places) = match args {
                    [v] => (self.eval(v)?, 0),
                    [v, p] => {
                        let places = self.eval(p)?.number()?.to_f64();
                        if !(0.0..=12.0).contains(&places) {
                            return Err(Fail::Other("round() takes 0 to 12 places".into()));
                        }
                        (self.eval(v)?, places as u32)
                    }
                    _ => return Err(Fail::Other("round() takes a number and places".into())),
                };
                if let Val::Json(list) = &value
                    && let Value::Array(items) = list.as_ref()
                {
                    self.spend(items.len())?;
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        out.push(json_number(Val::from_json(item).number()?.round(places)));
                    }
                    return Ok(Val::Json(Cow::Owned(Value::Array(out))));
                }
                Ok(Val::Num(value.number()?.round(places)))
            }
            "abs" => {
                let [arg] = args else {
                    return Err(Fail::Other("abs() takes one number".into()));
                };
                let n = self.eval(arg)?.number()?;
                Ok(Val::Num(if n.is_negative() { n.negated() } else { n }))
            }
            "join" => {
                let (list, sep) = match args {
                    [l] => (self.eval(l)?, ", ".to_owned()),
                    [l, s] => {
                        let sep = match self.eval(s)? {
                            Val::Str(s) => s.into_owned(),
                            _ => return Err(Fail::Other("join() separates with a text".into())),
                        };
                        (self.eval(l)?, sep)
                    }
                    _ => return Err(Fail::Other("join() takes a list and a separator".into())),
                };
                let Val::Json(list) = list else {
                    return Err(Fail::Other("join() needs a list".into()));
                };
                let Value::Array(items) = list.as_ref() else {
                    return Err(Fail::Other("join() needs a list".into()));
                };
                self.spend(items.len())?;
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(&sep);
                    }
                    let piece = self.display(&Val::from_json(item))?;
                    self.spend(piece.len() + sep.len())?;
                    out.push_str(&piece);
                    if out.len() > MAX_TEXT {
                        return Err(Fail::Other("join() gives more than 1 MB of text".into()));
                    }
                }
                Ok(Val::Str(Cow::Owned(out)))
            }
            other => Err(Fail::Other(format!(
                "there is no function {other}(){}",
                suggest(
                    other,
                    &["sum", "avg", "min", "max", "count", "round", "abs", "join"]
                )
                .map_or(String::new(), |h| format!("; {h}"))
            ))),
        }
    }

    /// A value as text in a sentence.
    fn display(&self, v: &Val) -> Result<String, Fail> {
        Ok(match v {
            Val::Null => String::new(),
            Val::Bool(b) => b.to_string(),
            Val::Num(n) => n.to_string(),
            Val::Str(s) => s.to_string(),
            // A number too large to calculate with, as it was written.
            Val::Json(n) if n.is_number() => n.to_string(),
            Val::Json(_) => {
                return Err(Fail::Other(format!(
                    "{} cannot stand in a text; use join() for a list, or name one of its parts",
                    v.kind()
                )));
            }
        })
    }

    fn filter(&mut self, value: Val<'a>, filter: &Filter) -> Result<Val<'a>, Fail> {
        let arg_number = |i: usize| -> Result<Option<u32>, Fail> {
            match filter.args.get(i) {
                None => Ok(None),
                Some(Tok::Num(n)) => {
                    let places = n.to_f64();
                    if (0.0..=12.0).contains(&places) && places.fract() == 0.0 {
                        Ok(Some(places as u32))
                    } else {
                        Err(Fail::Other(format!(
                            "{} takes 0 to 12 decimal places",
                            filter.name
                        )))
                    }
                }
                Some(_) => Err(Fail::Other(format!(
                    "{} takes a number of decimal places",
                    filter.name
                ))),
            }
        };
        let arg_text = |i: usize| -> Option<String> {
            match filter.args.get(i) {
                Some(Tok::Str(s) | Tok::Ident(s)) => Some(s.clone()),
                Some(Tok::Num(n)) => Some(n.to_string()),
                _ => None,
            }
        };
        let text = |s: String| Val::Str(Cow::Owned(s));
        Ok(match filter.name.as_str() {
            "default" => {
                if matches!(value, Val::Null) || matches!(&value, Val::Str(s) if s.is_empty()) {
                    match filter.args.first() {
                        Some(Tok::Num(n)) => Val::Num(*n),
                        Some(Tok::Str(s) | Tok::Ident(s)) => text(s.clone()),
                        _ => text(String::new()),
                    }
                } else {
                    value
                }
            }
            "number" => {
                let n = value.number()?;
                text(match arg_number(0)? {
                    Some(places) => self.locale.number(n, places),
                    None => self.locale.number_auto(n, 6),
                })
            }
            "currency" => {
                let n = value.number()?;
                let Some(code) = arg_text(0) else {
                    return Err(Fail::Other(
                        "currency needs a code, as in \"| currency:EUR\"".into(),
                    ));
                };
                if code.len() > 8 {
                    return Err(Fail::Other("that is not a currency code".into()));
                }
                text(self.locale.currency(n, &code, arg_number(1)?))
            }
            "percent" => {
                let n = value.number()?;
                text(
                    self.locale
                        .percent(n, arg_number(0)?.unwrap_or(0))
                        .map_err(|e| e.to_string())?,
                )
            }
            "date" => {
                let Val::Str(raw) = &value else {
                    return Err(Fail::Other(format!(
                        "date needs a date such as \"2026-12-18\", found {}",
                        value.kind()
                    )));
                };
                let Some(date) = Date::parse(raw) else {
                    return Err(Fail::Other(format!(
                        "\"{}\" is not a date; write it as \"2026-12-18\"",
                        clip(raw)
                    )));
                };
                let style = arg_text(0).unwrap_or_else(|| "long".into());
                text(self.locale.date(date, &style))
            }
            "upper" | "lower" => {
                let shown = self.display(&value)?;
                self.spend(shown.len())?;
                text(if filter.name == "upper" {
                    shown.to_uppercase()
                } else {
                    shown.to_lowercase()
                })
            }
            other => {
                return Err(Fail::Other(format!(
                    "there is no format \"{other}\"{}",
                    suggest(
                        other,
                        &[
                            "number", "currency", "percent", "date", "upper", "lower", "default"
                        ]
                    )
                    .map_or(String::new(), |h| format!("; {h}"))
                )));
            }
        })
    }

    /// Evaluates `expr | filters` as written between `{{` and `}}`.
    fn evaluate(&mut self, src: &str) -> Result<(Val<'a>, bool), Fail> {
        // Reading an expression costs as much as it is long.
        self.spend(READING_COST + src.len() / 4)?;
        let (expr, filters) = parse(src)?;
        self.run(&expr, &filters)
    }

    /// Calculates an expression that is read, and formats the result.
    fn run(&mut self, expr: &Expr, filters: &[Filter]) -> Result<(Val<'a>, bool), Fail> {
        let has_default = filters.first().is_some_and(|f| f.name == "default");
        self.quiet += usize::from(has_default);
        let found = self.eval(expr);
        self.quiet -= usize::from(has_default);
        let mut value = match found {
            Ok(v) => v,
            // A default stands in for a value that does not exist.
            Err(Fail::Missing(..)) if has_default => Val::Null,
            Err(e) => return Err(e),
        };
        for filter in filters {
            value = self.filter(value, filter)?;
        }
        Ok((value, !filters.is_empty()))
    }

    fn report(&mut self, fail: Fail) {
        match fail {
            Fail::Missing(message, hint) => {
                let hint = hint
                    .or_else(|| Some("add \"| default:''\" if the value may be absent".to_owned()));
                self.error(message, hint);
            }
            Fail::Other(message) => self.error(message, None),
            Fail::Stopped => {}
        }
    }

    // ---- filling in

    /// Whether a text is a diagram in the Mermaid notation. There braces
    /// have a meaning of their own, as in `A{{Prepare}}`, so it is taken as
    /// it is.
    fn is_notation(&self, map: &Map<String, Value>, key: &str) -> bool {
        match key {
            "diagram" => map.get("type").is_none(),
            "source" => match map.get("type") {
                Some(kind) => kind == "diagram",
                None => self.path.last().is_some_and(|p| p == "diagram"),
            },
            _ => false,
        }
    }

    /// Whether the text under a key is a formula: in an element, or as the
    /// `equation` of a slide. A shape or a parameter may have such a name.
    fn is_formula(&self, map: &Map<String, Value>, key: &str) -> bool {
        match key {
            "tex" => match map.get("type") {
                Some(kind) => kind == "equation" || kind == "math",
                None => self.path.last().is_some_and(|p| p == "equation"),
            },
            "equation" => {
                map.get("type").is_none()
                    && !self
                        .path
                        .iter()
                        .any(|p| matches!(p.as_str(), "with" | "texts" | "params"))
            }
            _ => false,
        }
    }

    fn string(&mut self, s: &str) -> Value {
        let in_formula = std::mem::take(&mut self.formula);
        if !s.contains("{{") {
            return Value::String(s.to_owned());
        }
        // One placeholder and nothing else, not even a space, keeps the kind
        // of its value: a number stays a number, a list a list.
        if let Some(inner) = s.strip_prefix("{{").and_then(|r| r.strip_suffix("}}"))
            && !inner.contains("{{")
            && !inner.contains("}}")
        {
            if self.spend(READING_COST + inner.len() / 4).is_err() {
                return Value::Null;
            }
            let read = parse(inner)
                .map_err(Fail::from)
                .and_then(|(expr, filters)| {
                    let written = filters.is_empty() && self.written(&expr);
                    let (value, _) = self.run(&expr, &filters)?;
                    Ok((value, written))
                });
            return match read {
                Ok((value, written)) => {
                    // What the data holds is values, not parts of a
                    // presentation: an object of the data is only handed
                    // on to a component, never put into the document.
                    if !written && let Val::Json(found) = &value {
                        if self.spend(weight(found)).is_err() {
                            return Value::Null;
                        }
                        if holds_object(found) {
                            if self.handing == 0 {
                                self.error(
                                    "an object of the data cannot stand here",
                                    Some("name one of its parts, as in {{item.name}}; a component takes a whole object in \"with\"".into()),
                                );
                                return Value::Null;
                            }
                            self.handed += 1;
                        }
                    }
                    value.into_json()
                }
                Err(fail) => {
                    self.report(fail);
                    Value::Null
                }
            };
        }
        let mut place = TexPlace::default();
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(at) = rest.find("{{") {
            // `\{{` is two braces, not a placeholder.
            // In a formula `\\\\` ends a line, and what follows is one.
            let signs = rest[..at].len() - rest[..at].trim_end_matches('\\').len();
            if signs > 0 && !(in_formula && signs.is_multiple_of(2)) {
                out.push_str(&rest[..at - 1]);
                out.push_str("{{");
                if in_formula {
                    place.read(&rest[..at - 1]);
                    place.read("{{");
                }
                rest = &rest[at + 2..];
                continue;
            }
            out.push_str(&rest[..at]);
            if in_formula {
                place.read(&rest[..at]);
            }
            let after = &rest[at + 2..];
            let Some(end) = after.find("}}") else {
                self.error(
                    "a placeholder is opened with {{ but not closed with }}",
                    Some("write \\\\{{ for two braces that are meant as text".into()),
                );
                return Value::String(out);
            };
            match self.evaluate(&after[..end]) {
                Ok((value, _)) => match self.display(&value) {
                    Ok(text) if in_formula => {
                        match as_tex(&text, &place) {
                            Ok(tex) => out.push_str(&tex),
                            Err(fail) => self.report(fail),
                        }
                        place.next = None;
                    }
                    Ok(text) => out.push_str(&text),
                    Err(fail) => self.report(fail),
                },
                Err(fail) => self.report(fail),
            }
            // The text does not grow beyond what the document may hold.
            if self.bytes.saturating_add(out.len()) > self.limits.max_bytes {
                self.bytes = self.bytes.saturating_add(out.len());
                self.check_size();
            }
            if self.stopped {
                return Value::String(String::new());
            }
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        Value::String(out)
    }

    fn value(&mut self, v: &'a Value) -> Value {
        if self.stopped {
            return Value::Null;
        }
        if self.depth >= MAX_DEPTH {
            self.stop("the document is nested too deeply".into());
            return Value::Null;
        }
        self.depth += 1;
        let out = match v {
            Value::String(s) => {
                let out = self.string(s);
                self.count(&out);
                out
            }
            Value::Array(items) => {
                self.nodes += 1;
                Value::Array(self.items(items))
            }
            Value::Object(map) if is_directive(map) => {
                // A directive that is not inside a list gives a list.
                let mut out = Vec::new();
                self.directive(map, &mut out);
                self.nodes += 1;
                Value::Array(out)
            }
            Value::Object(map) => {
                self.nodes += 1;
                let mut out = Map::new();
                for (key, value) in map {
                    self.bytes = self.bytes.saturating_add(key.len());
                    self.check_size();
                    if self.stopped {
                        break;
                    }
                    let filled = match value {
                        Value::String(s) if self.is_notation(map, key) && !is_lone(s) => {
                            let whole = Value::String(s.clone());
                            self.count(&whole);
                            whole
                        }
                        _ => {
                            self.formula = value.is_string() && self.is_formula(map, key);
                            // The values a change hands to the placeholders
                            // of a file are only read as values again.
                            let hands = key == "with"
                                && map.contains_key("slide")
                                && self.path.first().is_some_and(|p| p == "changes")
                                // A change itself, not something in it that
                                // is called like one.
                                && self.path[1..].iter().all(|p| {
                                    p == "content"
                                        || p == "else"
                                        || p == "empty"
                                        || p.bytes().all(|b| b.is_ascii_digit())
                                });
                            self.handing += usize::from(hands);
                            let filled = self.at(key, |e| e.value(value));
                            self.handing -= usize::from(hands);
                            filled
                        }
                    };
                    out.insert(key.clone(), filled);
                }
                Value::Object(out)
            }
            other => {
                self.nodes += 1;
                other.clone()
            }
        };
        self.depth -= 1;
        self.check_size();
        out
    }

    fn items(&mut self, items: &'a [Value]) -> Vec<Value> {
        let mut out = Vec::with_capacity(items.len().min(4096));
        for (i, item) in items.iter().enumerate() {
            if self.stopped {
                break;
            }
            self.at(&i.to_string(), |e| match item {
                Value::Object(map) if is_directive(map) => e.directive(map, &mut out),
                other => {
                    let filled = e.value(other);
                    out.push(filled);
                }
            });
        }
        out
    }

    /// The content of a directive as a list, whatever way it was written.
    fn body(&mut self, key: &str, v: Option<&'a Value>, out: &mut Vec<Value>) {
        match v {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                let filled = self.at(key, |e| e.items(items));
                out.extend(filled);
            }
            Some(other) => {
                let filled = self.at(key, |e| e.value(other));
                out.push(filled);
            }
        }
    }

    fn directive(&mut self, map: &'a Map<String, Value>, out: &mut Vec<Value>) {
        // Every repetition, condition and use of a component costs, also
        // one that gives nothing.
        if self.stopped || self.spend(DIRECTIVE_COST).is_err() {
            return;
        }
        if self.depth >= MAX_DEPTH {
            self.stop("the document is nested too deeply".into());
            return;
        }
        self.depth += 1;
        match map.get("type").and_then(Value::as_str) {
            Some("each") => self.each(map, out),
            Some("if") => self.condition(map, out),
            _ => self.component(map, out),
        }
        self.depth -= 1;
    }

    fn known_keys(&mut self, map: &Map<String, Value>, allowed: &[&str]) {
        for key in map.keys() {
            if key != "type" && !allowed.contains(&key.as_str()) {
                let hint = suggest(key, allowed);
                self.at(key, |e| {
                    e.error(
                        format!(
                            "unknown property \"{key}\" (allowed: {})",
                            allowed.join(", ")
                        ),
                        hint,
                    );
                });
            }
        }
    }

    fn each(&mut self, map: &'a Map<String, Value>, out: &mut Vec<Value>) {
        self.known_keys(map, &["in", "as", "index", "let", "content", "empty"]);
        let lets: Vec<(&'a String, &'a String)> = match map.get("let") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Object(o)) if o.len() <= MAX_LETS => {
                let mut lets = Vec::new();
                for (key, value) in o {
                    match value {
                        Value::String(expr) if is_name(key) => lets.push((key, expr)),
                        _ => {
                            self.at("let", |e| {
                                e.at(key, |e| {
                                    e.error(
                                        "a value in \"let\" is a name with an expression",
                                        None,
                                    );
                                });
                            });
                            return;
                        }
                    }
                }
                // Putting them in order means reading them all.
                let reading =
                    lets.iter().map(|(_, e)| e.len()).sum::<usize>() + lets.len() * lets.len();
                if self.spend(reading).is_err() {
                    return;
                }
                match order_lets(&lets) {
                    Ok(ordered) => ordered,
                    Err(name) => {
                        self.at("let", |e| {
                            e.error(format!("\"{name}\" is calculated from itself"), None);
                        });
                        return;
                    }
                }
            }
            Some(_) => {
                self.at("let", |e| {
                    e.error(
                        format!("\"let\" is an object of at most {MAX_LETS} named expressions"),
                        None,
                    );
                });
                return;
            }
        };
        let Some(Value::String(source)) = map.get("in") else {
            self.error(
                "\"each\" needs \"in\": the list to go through",
                Some("for example \"in\": \"items\"".into()),
            );
            return;
        };
        let name = match map.get("as") {
            None => "item",
            Some(Value::String(name)) if is_name(name) => name.as_str(),
            Some(_) => {
                self.at("as", |e| {
                    e.error("\"as\" is a name of letters, digits and _", None);
                });
                return;
            }
        };
        let index = match map.get("index") {
            None => None,
            Some(Value::String(name)) if is_name(name) => Some(name.as_str()),
            Some(_) => {
                self.at("index", |e| {
                    e.error("\"index\" is a name of letters, digits and _", None);
                });
                return;
            }
        };
        if self.spend(READING_COST + source.len() / 4).is_err() {
            return;
        }
        // The entries of a list the author wrote are the author's too.
        let written =
            parse(source).is_ok_and(|(expr, filters)| filters.is_empty() && self.written(&expr));
        let list = match self.at("in", |e| e.evaluate(source)) {
            Ok((value, _)) => value,
            Err(fail) => {
                self.at("in", |e| e.report(fail));
                return;
            }
        };
        let entries: Vec<Cow<'a, Value>> = match list {
            Val::Json(Cow::Borrowed(Value::Array(items))) => {
                items.iter().map(Cow::Borrowed).collect()
            }
            Val::Json(Cow::Owned(Value::Array(items))) => {
                items.into_iter().map(Cow::Owned).collect()
            }
            Val::Null => Vec::new(),
            Val::Str(text) if text.is_empty() => Vec::new(),
            other => {
                let kind = other.kind();
                self.at("in", |e| {
                    e.error(format!("\"each\" goes through a list, found {kind}"), None);
                });
                return;
            }
        };
        if entries.is_empty() {
            self.body("empty", map.get("empty"), out);
            return;
        }
        for (i, entry) in entries.into_iter().enumerate() {
            if self.stopped || self.spend(ROUND_COST).is_err() {
                return;
            }
            let before = self.scope.len();
            self.scope.push(Held {
                name: name.to_owned(),
                value: entry,
                written,
            });
            if let Some(index) = index {
                self.scope.push(Held {
                    name: index.to_owned(),
                    value: Cow::Owned(Value::from(i as u64 + 1)),
                    written: true,
                });
            }
            let mut failed = false;
            for (key, expr) in &lets {
                match self.at("let", |e| e.at(key, |e| e.evaluate(expr))) {
                    Ok((value, _)) => {
                        // What a calculated value weighs is paid for, so
                        // that calculating cannot hoard text.
                        if self.spend(value.cost()).is_err() {
                            failed = true;
                            break;
                        }
                        self.scope.push(Held {
                            name: (*key).clone(),
                            value: Cow::Owned(value.into_json()),
                            written: false,
                        });
                    }
                    Err(fail) => {
                        self.at("let", |e| e.at(key, |e| e.report(fail)));
                        failed = true;
                        break;
                    }
                }
            }
            if failed {
                self.scope.truncate(before);
                return;
            }
            self.body("content", map.get("content"), out);
            self.scope.truncate(before);
        }
    }

    fn condition(&mut self, map: &'a Map<String, Value>, out: &mut Vec<Value>) {
        self.known_keys(map, &["test", "content", "else"]);
        let Some(Value::String(test)) = map.get("test") else {
            self.error(
                "\"if\" needs \"test\": what has to be true",
                Some("for example \"test\": \"total > 1000\"".into()),
            );
            return;
        };
        if self.spend(READING_COST + test.len() / 4).is_err() {
            return;
        }
        let truth = self.at("test", |e| match parse(test) {
            Ok((expr, filters)) if filters.is_empty() => e.truth(&expr),
            Ok(_) => Err(Fail::Other("a test takes no format".into())),
            Err(message) => Err(Fail::Other(message)),
        });
        match truth {
            Ok(true) => self.body("content", map.get("content"), out),
            Ok(false) => self.body("else", map.get("else"), out),
            Err(fail) => self.at("test", |e| e.report(fail)),
        }
    }

    fn component(&mut self, map: &'a Map<String, Value>, out: &mut Vec<Value>) {
        if self.spend(COMPONENT_COST).is_err() {
            return;
        }
        self.known_keys(map, &["component", "with"]);
        let Some(Value::String(name)) = map.get("component") else {
            self.error(
                "\"use\" needs \"component\": the name of the component",
                None,
            );
            return;
        };
        let Some(Value::Object(component)) = self.components.and_then(|c| c.get(name)) else {
            let names: Vec<&str> = self
                .components
                .map(|c| c.keys().map(String::as_str).collect())
                .unwrap_or_default();
            let hint = suggest(name, &names);
            self.at("component", |e| {
                e.error(format!("there is no component named \"{name}\""), hint);
            });
            return;
        };
        if self.using.iter().any(|u| u == name) {
            self.error(format!("the component \"{name}\" uses itself"), None);
            return;
        }
        if self.using.len() >= MAX_COMPONENT_DEPTH {
            self.error(
                format!("components are nested more than {MAX_COMPONENT_DEPTH} deep"),
                None,
            );
            return;
        }
        let params: Option<&'a Map<String, Value>> = match component.get("params") {
            Some(Value::Object(params)) => Some(params),
            _ => None,
        };
        let has_param = |key: &str| params.is_some_and(|p| p.contains_key(key));
        // What the caller hands over is filled in where the caller stands.
        let mut given: Vec<Held<'a>> = Vec::new();
        match map.get("with") {
            None | Some(Value::Null) => {}
            Some(Value::Object(with)) => {
                for (key, value) in with {
                    if !has_param(key) {
                        let names: Vec<&str> = params
                            .map(|p| p.keys().map(String::as_str).collect())
                            .unwrap_or_default();
                        let hint = suggest(key, &names);
                        self.at("with", |e| {
                            e.at(key, |e| {
                                e.error(
                                    format!("the component \"{name}\" has no parameter \"{key}\""),
                                    hint,
                                );
                            });
                        });
                        continue;
                    }
                    // A parameter is the author's own, unless an object
                    // of the data was handed on in it.
                    let handed = self.handed;
                    self.handing += 1;
                    let filled = self.at("with", |e| e.at(key, |e| e.value(value)));
                    self.handing -= 1;
                    given.push(Held {
                        name: key.clone(),
                        value: Cow::Owned(filled),
                        written: self.handed == handed,
                    });
                }
            }
            Some(_) => {
                self.at("with", |e| {
                    e.error("\"with\" is an object of parameters", None)
                });
                return;
            }
        }
        let floor = self.scope_floor;
        let before = self.scope.len();
        self.scope_floor = before;
        for (key, default) in params.into_iter().flatten() {
            if !given.iter().any(|held| held.name == *key) {
                self.scope.push(Held {
                    name: key.clone(),
                    value: Cow::Borrowed(default),
                    written: true,
                });
            }
        }
        self.scope.extend(given);
        self.using.push(name.clone());
        // Problems inside a component are reported where it is defined.
        let path = std::mem::replace(&mut self.path, vec!["components".to_owned(), name.clone()]);
        self.body("content", component.get("content"), out);
        self.path = path;
        self.using.pop();
        self.scope.truncate(before);
        self.scope_floor = floor;
    }
}

/// The most calculated values in one `let`.
const MAX_LETS: usize = 100;

/// The names an expression starts its paths with.
fn roots(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Path(segs) => {
            if let Some(Seg::Key(name)) = segs.first() {
                out.push(name.clone());
            }
        }
        Expr::Call(_, args) => args.iter().for_each(|a| roots(a, out)),
        Expr::Not(inner) | Expr::Neg(inner) => roots(inner, out),
        Expr::Binary(_, a, b) => {
            roots(a, out);
            roots(b, out);
        }
        _ => {}
    }
}

/// Puts calculated values in an order in which each one comes after those
/// it is calculated from. Gives the name of one that depends on itself.
fn order_lets<'a>(
    lets: &[(&'a String, &'a String)],
) -> Result<Vec<(&'a String, &'a String)>, String> {
    let needs: Vec<Vec<usize>> = lets
        .iter()
        .map(|(_, expr)| {
            let mut names = Vec::new();
            // An expression that cannot be read is reported when it is
            // calculated.
            if let Ok((parsed, _)) = parse(expr) {
                roots(&parsed, &mut names);
            }
            lets.iter()
                .enumerate()
                .filter(|(_, (name, _))| names.iter().any(|n| n == *name))
                .map(|(i, _)| i)
                .collect()
        })
        .collect();
    let mut done = vec![false; lets.len()];
    let mut ordered = Vec::with_capacity(lets.len());
    while ordered.len() < lets.len() {
        let before = ordered.len();
        for i in 0..lets.len() {
            if !done[i] && needs[i].iter().all(|&n| done[n] && n != i) {
                done[i] = true;
                ordered.push(lets[i]);
            }
        }
        if ordered.len() == before {
            let stuck = done.iter().position(|d| !d).unwrap_or(0);
            return Err(lets[stuck].0.clone());
        }
    }
    Ok(ordered)
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

fn is_directive(map: &Map<String, Value>) -> bool {
    matches!(
        map.get("type").and_then(Value::as_str),
        Some("each" | "if" | "use")
    )
}

fn compare(op: &str, left: &Val, right: &Val) -> Result<bool, String> {
    use std::cmp::Ordering;
    let ordering = match (left, right) {
        (Val::Num(a), Val::Num(b)) => a.cmp_value(b),
        (Val::Str(a), Val::Str(b)) => Some(a.as_ref().cmp(b.as_ref())),
        (Val::Bool(a), Val::Bool(b)) => Some(a.cmp(b)),
        (Val::Null, Val::Null) => Some(Ordering::Equal),
        // A number written as text, as it comes from a table of data.
        (Val::Num(a), Val::Str(b)) => Decimal::parse(b).and_then(|b| a.cmp_value(&b)),
        (Val::Str(a), Val::Num(b)) => Decimal::parse(a).and_then(|a| a.cmp_value(b)),
        _ => None,
    };
    match (op, ordering) {
        ("==", o) => Ok(o == Some(Ordering::Equal)),
        ("!=", o) => Ok(o != Some(Ordering::Equal)),
        (_, None) => Err(format!(
            "{} and {} cannot be compared with {op}",
            left.kind(),
            right.kind()
        )),
        ("<", Some(o)) => Ok(o == Ordering::Less),
        ("<=", Some(o)) => Ok(o != Ordering::Greater),
        (">", Some(o)) => Ok(o == Ordering::Greater),
        (_, Some(o)) => Ok(o != Ordering::Less),
    }
}

/// Whether a document asks for data to be filled in.
pub fn is_template(doc: &Map<String, Value>) -> bool {
    doc.contains_key("data") || doc.contains_key("components") || doc.contains_key("let")
}

/// The language code of a document: written out, or one text of the
/// data, as in `"lang": "{{lang}}"`. Numbers and dates are written as the
/// language asks, so it is known before anything is filled in; that is
/// why it cannot be calculated.
fn language_code<'d>(doc: &'d Map<String, Value>, data: &'d Map<String, Value>) -> Option<&'d str> {
    let Some(code) = doc.get("lang").and_then(Value::as_str) else {
        return Some("en");
    };
    if !code.contains("{{") {
        return Some(code);
    }
    let name = code
        .strip_prefix("{{")
        .and_then(|rest| rest.strip_suffix("}}"))
        .map(str::trim)
        .filter(|name| is_name(name))?;
    data.get(name)
        .and_then(Value::as_str)
        .filter(|code| !code.contains("{{"))
}

/// The language and the region of a code such as "de-CH".
fn language(code: &str) -> (&str, Option<&str>) {
    let mut parts = code.split(['-', '_']);
    let lang = parts.next().unwrap_or("en");
    // In "de-Latn-CH" the region is the part of two letters.
    let region = parts.find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()));
    (lang, region)
}

/// The values a document can name: its own `data`, with the data handed
/// over laid over it key by key, and what `let` calculates from them.
/// Also says how much of the budget for calculating that took.
pub fn scope(
    doc: &Map<String, Value>,
    data: Option<&Value>,
    limits: &FillLimits,
) -> Result<(Map<String, Value>, usize), Vec<Problem>> {
    let mut problems = Vec::new();
    let mut merged = match doc.get("data") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => {
            problems.push(Problem {
                path: "/data".into(),
                message: "\"data\" is an object of named values".into(),
                hint: None,
            });
            Map::new()
        }
    };
    match data {
        None | Some(Value::Null) => {}
        Some(Value::Object(o)) => {
            for (k, v) in o {
                merged.insert(k.clone(), v.clone());
            }
        }
        Some(_) => problems.push(Problem {
            path: String::new(),
            message: "the data handed over is not an object of named values".into(),
            hint: None,
        }),
    }
    let _components = match doc.get("components") {
        None | Some(Value::Null) => None,
        Some(Value::Object(o)) => {
            for (name, component) in o {
                let ok = match component {
                    Value::Object(c) => c.keys().all(|k| k == "params" || k == "content"),
                    _ => false,
                };
                if !ok {
                    problems.push(Problem {
                        path: format!("/components/{name}"),
                        message: "a component is an object with \"params\" and \"content\"".into(),
                        hint: None,
                    });
                }
            }
            Some(o)
        }
        Some(_) => {
            problems.push(Problem {
                path: "/components".into(),
                message: "\"components\" is an object of named components".into(),
                hint: None,
            });
            None
        }
    };
    let code = language_code(doc, &merged).map(str::to_owned);
    if code.is_none() {
        problems.push(Problem {
            path: "/lang".into(),
            message: "the language cannot be calculated".into(),
            hint: Some(
                "write it out, as in \"lang\": \"de\", or name one text of the data, as in \"lang\": \"{{lang}}\""
                    .into(),
            ),
        });
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let code = code.unwrap_or_default();
    let (lang, region) = language(&code);
    let mut work = 0;
    // Calculated values join the data, one after the other.
    match doc.get("let") {
        None | Some(Value::Null) => {}
        Some(Value::Object(o))
            if o.len() <= MAX_LETS && o.iter().all(|(k, v)| is_name(k) && v.is_string()) =>
        {
            let lets: Vec<(&String, &String)> = o
                .iter()
                .filter_map(|(k, v)| match v {
                    Value::String(expr) => Some((k, expr)),
                    _ => None,
                })
                .collect();
            let ordered = order_lets(&lets).map_err(|name| {
                vec![Problem {
                    path: format!("/let/{name}"),
                    message: format!("\"{name}\" is calculated from itself"),
                    hint: None,
                }]
            })?;
            for (name, expr) in ordered {
                let data = Value::Object(std::mem::take(&mut merged));
                let mut expander = Expander::new(&data, None, Locale::of(lang, region), limits);
                expander.work = work;
                expander.path = vec!["let".to_owned(), name.clone()];
                let result = expander.evaluate(expr).map(|(v, _)| v.into_json());
                if let Err(fail) = result {
                    expander.report(fail);
                    return Err(expander.problems);
                }
                if let Ok(value) = &result {
                    // What a calculated value weighs is paid for.
                    let weighs = weight(value);
                    if expander.spend(weighs).is_err() {
                        return Err(expander.problems);
                    }
                }
                work = expander.work;
                // It was built as an object above.
                merged = match data {
                    Value::Object(map) => map,
                    _ => Map::new(),
                };
                if let Ok(value) = result {
                    merged.insert(name.clone(), value);
                }
            }
        }
        Some(_) => {
            return Err(vec![Problem {
                path: "/let".into(),
                message: format!("\"let\" is an object of at most {MAX_LETS} named expressions"),
                hint: Some("for example \"let\": {\"net\": \"sum(items.*.amount)\"}".into()),
            }]);
        }
    }
    Ok((merged, work))
}

/// Fills the data into a document and resolves repetition, conditions and
/// components. `data` given by the caller is laid over the document's own
/// `data`, key by key. The result has no `data` and no `components` left.
pub fn expand(
    doc: &Map<String, Value>,
    data: Option<&Value>,
    limits: &FillLimits,
) -> Result<Map<String, Value>, Vec<Problem>> {
    expand_with_values(doc, data, limits).map(|(filled, _)| filled)
}

/// A filled document, and the values it was filled with.
pub type Filled = (Map<String, Value>, Map<String, Value>);

/// As [`expand`], and also gives the values that were filled in: the data
/// with what `let` calculated.
pub fn expand_with_values(
    doc: &Map<String, Value>,
    data: Option<&Value>,
    limits: &FillLimits,
) -> Result<Filled, Vec<Problem>> {
    let (merged, work) = scope(doc, data, limits)?;
    let components = match doc.get("components") {
        Some(Value::Object(o)) => Some(o),
        _ => None,
    };
    let code = language_code(doc, &merged).unwrap_or("en").to_owned();
    let (lang, region) = language(&code);
    let data = Value::Object(merged);
    let mut expander = Expander::new(&data, components, Locale::of(lang, region), limits);
    expander.work = work;
    let mut out = Map::new();
    for (key, value) in doc {
        if key == "data" || key == "components" || key == "let" {
            continue;
        }
        let filled = expander.at(key, |e| e.value(value));
        out.insert(key.clone(), filled);
    }
    let problems = std::mem::take(&mut expander.problems);
    drop(expander);
    match data {
        Value::Object(values) if problems.is_empty() => Ok((out, values)),
        _ => Err(problems),
    }
}

/// Fills the placeholders of texts that are not part of the document, such
/// as the texts of a file that is changed, with values that were worked
/// out before. Each text holds placeholders `{{ ... }}`; what comes back is
/// the text they stand for, in the same order.
///
/// `values` is an object. `work` is what filling has cost so far; it is
/// counted on, so that all texts of a request share one budget. `own` lies
/// over the values: names that are known for these texts only.
pub fn texts(
    values: &Value,
    own: &BTreeMap<String, Value>,
    lang: Option<&str>,
    texts: &[String],
    limits: &FillLimits,
    work: &mut usize,
) -> Result<Vec<String>, Vec<Problem>> {
    // A text of one placeholder alone would keep the kind of its value; a
    // character in front makes it text, formatted as in a sentence.
    const MARK: char = '\u{1}';
    let mut doc = Map::new();
    doc.insert(
        "texts".into(),
        Value::Array(
            texts
                .iter()
                .map(|t| Value::String(format!("{MARK}{t}")))
                .collect(),
        ),
    );
    let (lang, region) = language(lang.unwrap_or("en"));
    let mut expander = Expander::new(values, None, Locale::of(lang, region), limits);
    expander.work = *work;
    expander.scope.extend(own.iter().map(|(name, value)| Held {
        name: name.clone(),
        value: Cow::Borrowed(value),
        written: false,
    }));
    let filled = match doc.get("texts") {
        Some(list) => expander.at("texts", |e| e.value(list)),
        None => Value::Null,
    };
    *work = expander.work;
    if !expander.problems.is_empty() {
        return Err(expander.problems);
    }
    Ok(match filled {
        Value::Array(items) => items
            .into_iter()
            .map(|v| match v {
                Value::String(s) => s.trim_start_matches(MARK).to_owned(),
                _ => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fill(doc: Value) -> Result<Value, Vec<Problem>> {
        let Value::Object(map) = doc else {
            panic!("not an object")
        };
        expand(&map, None, &FillLimits::default()).map(Value::Object)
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
        let Value::Object(doc) = json!({"data": {"a": 1, "b": 2}, "content": ["{{a}}{{b}}"]})
        else {
            panic!()
        };
        let out = expand(&doc, Some(&json!({"a": 9})), &FillLimits::default()).expect("ok");
        assert_eq!(out["content"][0], "92");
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
        let Value::Object(doc) = json!({"data": {"l": list}, "content": body}) else {
            panic!()
        };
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
        let Value::Object(doc) = json!({"data": {"l": list}, "content": many}) else {
            panic!()
        };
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
