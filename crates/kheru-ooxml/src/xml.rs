//! A small XML writer and a bounded XML reader.
//!
//! The writer escapes everything it is given and drops characters XML cannot
//! hold, so hostile text can never produce a broken or different document.
//! The reader refuses document type declarations (and with them entity
//! expansion), keeps namespaces, and stops at the limits it is given.

use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::sync::Arc;

use crate::error::{Error, Limits, Result, limit};

/// The namespace bound to the prefix `xml`.
pub const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Whether XML 1.0 can hold this character.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

fn push_escaped(out: &mut String, s: &str, attr: bool) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\t' | '\n' if attr => {
                let _ = write!(out, "&#{};", c as u32);
            }
            '\r' => out.push_str("&#13;"),
            c if is_xml_char(c) => out.push(c),
            _ => {}
        }
    }
}

struct Escaper<'a> {
    out: &'a mut String,
    attr: bool,
}

impl fmt::Write for Escaper<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        push_escaped(self.out, s, self.attr);
        Ok(())
    }
}

/// Writes XML into a string.
///
/// ```
/// use kheru_ooxml::xml::XmlWriter;
/// let mut w = XmlWriter::new();
/// w.start("a:off").attr("x", 1).attr("y", 2).end();
/// assert_eq!(w.finish(), r#"<a:off x="1" y="2"/>"#);
/// ```
#[derive(Debug, Default)]
pub struct XmlWriter {
    buf: String,
    /// Where each open element's name sits in `buf`.
    stack: Vec<(usize, usize)>,
    /// Whether the last start tag still lacks its `>`.
    tag_open: bool,
}

impl XmlWriter {
    /// A writer for a fragment.
    pub fn new() -> Self {
        Self::default()
    }

    /// A writer for a whole part, starting with the XML declaration.
    pub fn document() -> Self {
        let mut w = Self::default();
        w.buf
            .push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        w
    }

    fn close_tag(&mut self) {
        if self.tag_open {
            self.buf.push('>');
            self.tag_open = false;
        }
    }

    /// Opens an element. The name is written as given and must be a valid
    /// XML name; names never come from untrusted input.
    pub fn start(&mut self, name: &str) -> &mut Self {
        debug_assert!(is_name(name), "invalid element name {name:?}");
        self.close_tag();
        self.buf.push('<');
        let at = self.buf.len();
        self.buf.push_str(name);
        self.stack.push((at, name.len()));
        self.tag_open = true;
        self
    }

    /// Adds an attribute to the element just opened.
    pub fn attr(&mut self, name: &str, value: impl fmt::Display) -> &mut Self {
        debug_assert!(self.tag_open, "attribute {name:?} after content");
        debug_assert!(is_name(name), "invalid attribute name {name:?}");
        if self.tag_open {
            self.buf.push(' ');
            self.buf.push_str(name);
            self.buf.push_str("=\"");
            let _ = write!(
                Escaper {
                    out: &mut self.buf,
                    attr: true
                },
                "{value}"
            );
            self.buf.push('"');
        }
        self
    }

    /// Adds an attribute if there is a value.
    pub fn attr_opt(&mut self, name: &str, value: Option<impl fmt::Display>) -> &mut Self {
        if let Some(v) = value {
            self.attr(name, v);
        }
        self
    }

    /// Writes text.
    pub fn text(&mut self, text: &str) -> &mut Self {
        self.close_tag();
        push_escaped(&mut self.buf, text, false);
        self
    }

    /// Inserts XML that is already well-formed and escaped.
    pub fn raw(&mut self, xml: &str) -> &mut Self {
        self.close_tag();
        self.buf.push_str(xml);
        self
    }

    /// Closes the element opened last.
    pub fn end(&mut self) -> &mut Self {
        debug_assert!(!self.stack.is_empty(), "end without start");
        if let Some((at, len)) = self.stack.pop() {
            if self.tag_open {
                self.buf.push_str("/>");
                self.tag_open = false;
            } else {
                self.buf.push_str("</");
                self.buf.extend_from_within(at..at + len);
                self.buf.push('>');
            }
        }
        self
    }

    /// An element without content: `start(name)`, the attributes, `end()`.
    pub fn leaf(&mut self, name: &str, attrs: &[(&str, &dyn fmt::Display)]) -> &mut Self {
        self.start(name);
        for (k, v) in attrs {
            self.attr(k, v);
        }
        self.end()
    }

    /// An element with one attribute `val`, the commonest shape in OOXML.
    pub fn val(&mut self, name: &str, value: impl fmt::Display) -> &mut Self {
        self.start(name).attr("val", value).end()
    }

    /// An element that holds only text.
    pub fn text_elem(&mut self, name: &str, text: &str) -> &mut Self {
        self.start(name).text(text).end()
    }

    /// How many elements are open.
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// Closes everything still open and hands out the XML.
    pub fn finish(mut self) -> String {
        while !self.stack.is_empty() {
            self.end();
        }
        self.buf
    }
}

fn is_name_start(c: char) -> bool {
    c == '_' || c == ':' || c.is_alphabetic()
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || c == '-' || c == '.' || c.is_numeric() || c == '\u{B7}'
}

/// Whether `s` can be written as an element or attribute name.
pub fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(is_name_start) && chars.all(is_name_char)
}

/// An attribute of an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attr {
    /// The name as written, with its prefix.
    pub name: String,
    /// The namespace of a prefixed attribute. Unprefixed attributes have none.
    pub ns: Option<Arc<str>>,
    /// The value, unescaped.
    pub value: String,
}

/// An element or a piece of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A child element.
    Element(Element),
    /// Text, unescaped.
    Text(String),
}

/// An XML element with everything inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// The name as written, with its prefix.
    pub name: String,
    /// The namespace the name belongs to; empty if none.
    pub ns: Arc<str>,
    /// The attributes in document order, namespace declarations included.
    pub attrs: Vec<Attr>,
    /// The content in document order.
    pub children: Vec<Node>,
}

fn local_of(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

impl Element {
    /// A new element without attributes or content.
    pub fn new(name: &str, ns: &str) -> Self {
        Self {
            name: name.to_owned(),
            ns: Arc::from(ns),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    /// The name without its prefix.
    pub fn local(&self) -> &str {
        local_of(&self.name)
    }

    /// Whether this is the element `local` of namespace `ns`.
    pub fn is(&self, ns: &str, local: &str) -> bool {
        &*self.ns == ns && self.local() == local
    }

    /// The value of an unprefixed attribute.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns.is_none() && a.name == name)
            .map(|a| a.value.as_str())
    }

    /// The value of a prefixed attribute, by namespace and local name.
    pub fn attr_ns(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns.as_deref() == Some(ns) && local_of(&a.name) == local)
            .map(|a| a.value.as_str())
    }

    /// Sets an unprefixed attribute, replacing an existing one.
    pub fn set_attr(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self
            .attrs
            .iter_mut()
            .find(|a| a.ns.is_none() && a.name == name)
        {
            Some(a) => a.value = value,
            None => self.attrs.push(Attr {
                name: name.to_owned(),
                ns: None,
                value,
            }),
        }
    }

    /// Removes an unprefixed attribute.
    pub fn remove_attr(&mut self, name: &str) {
        self.attrs.retain(|a| !(a.ns.is_none() && a.name == name));
    }

    /// The child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The child elements, to change them.
    pub fn elements_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.children.iter_mut().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The first child element `local` of namespace `ns`.
    pub fn child(&self, ns: &str, local: &str) -> Option<&Element> {
        self.elements().find(|e| e.is(ns, local))
    }

    /// The first child element `local` of namespace `ns`, to change it.
    pub fn child_mut(&mut self, ns: &str, local: &str) -> Option<&mut Element> {
        self.elements_mut().find(|e| e.is(ns, local))
    }

    /// All child elements `local` of namespace `ns`.
    pub fn children_named<'a>(
        &'a self,
        ns: &'a str,
        local: &'a str,
    ) -> impl Iterator<Item = &'a Element> {
        self.elements().filter(move |e| e.is(ns, local))
    }

    /// Follows a path of child elements of one namespace.
    pub fn path(&self, ns: &str, locals: &[&str]) -> Option<&Element> {
        locals.iter().try_fold(self, |e, l| e.child(ns, l))
    }

    /// Visits this element and everything inside it, parents first.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Element)) {
        let mut todo = vec![self];
        while let Some(e) = todo.pop() {
            f(e);
            todo.extend(e.elements().collect::<Vec<_>>().into_iter().rev());
        }
    }

    /// All text inside this element, joined in document order.
    pub fn text(&self) -> String {
        let mut out = String::new();
        flatten_text(self, &mut out);
        out
    }

    /// Writes the element with everything inside it. Names that are not
    /// valid XML names are left out, with their content.
    pub fn write(&self, w: &mut XmlWriter) {
        if !is_name(&self.name) {
            return;
        }
        w.start(&self.name);
        for a in &self.attrs {
            if is_name(&a.name) {
                w.attr(&a.name, &a.value);
            }
        }
        for n in &self.children {
            match n {
                Node::Text(t) => {
                    w.text(t);
                }
                Node::Element(c) => c.write(w),
            }
        }
        w.end();
    }

    /// The element as an XML string, without a declaration.
    pub fn to_xml(&self) -> String {
        let mut w = XmlWriter::new();
        self.write(&mut w);
        w.finish()
    }

    /// The element as a whole part, with the XML declaration.
    pub fn to_document(&self) -> String {
        let mut w = XmlWriter::document();
        self.write(&mut w);
        w.finish()
    }
}

/// Collects text in document order. The depth of a parsed tree is bounded
/// by the reader's limit.
fn flatten_text(e: &Element, out: &mut String) {
    for n in &e.children {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::Element(c) => flatten_text(c, out),
        }
    }
}

struct Reader<'a> {
    src: &'a str,
    pos: usize,
    limits: &'a Limits,
    nodes: usize,
}

impl<'a> Reader<'a> {
    fn err<T>(&self, message: impl Into<String>) -> Result<T> {
        // Names come from the input and can be very long.
        let mut message: String = message.into();
        if message.chars().count() > 200 {
            message = message.chars().take(200).collect();
            message.push('…');
        }
        Err(Error::Xml {
            message,
            offset: self.pos,
        })
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws(&mut self) {
        let rest = self.rest();
        let trimmed = rest.trim_start_matches([' ', '\t', '\n', '\r']);
        self.pos += rest.len() - trimmed.len();
    }

    fn skip_past(&mut self, end: &str, what: &str) -> Result<()> {
        match self.rest().find(end) {
            Some(i) => {
                self.pos += i + end.len();
                Ok(())
            }
            None => self.err(format!("{what} is not closed")),
        }
    }

    fn name(&mut self) -> Result<&'a str> {
        let rest = self.rest();
        let len = rest
            .char_indices()
            .find(|&(_, c)| !is_name_char(c))
            .map_or(rest.len(), |(i, _)| i);
        let name = &rest[..len];
        if !is_name(name) {
            return self.err("a name was expected");
        }
        if name.starts_with(':') || name.ends_with(':') || name.matches(':').count() > 1 {
            return self.err(format!("\"{name}\" is not a valid qualified name"));
        }
        self.pos += len;
        Ok(name)
    }

    fn count_node(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > self.limits.max_xml_nodes {
            return Err(limit(
                "nodes in an XML part",
                self.limits.max_xml_nodes as u64,
            ));
        }
        if self.nodes.is_multiple_of(4096) {
            self.limits.in_time()?;
        }
        Ok(())
    }

    /// Unescapes text or an attribute value.
    fn unescape(&self, raw: &str, attr: bool) -> Result<String> {
        if !raw.contains('&') && !raw.contains('\r') && !(attr && raw.contains(['\t', '\n'])) {
            return Ok(raw.to_owned());
        }
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(c) = rest.chars().next() {
            if c == '&' {
                let Some(end) = rest.find(';') else {
                    return self.err("an entity is not closed with ';'");
                };
                let ent = &rest[1..end];
                let ch = match ent {
                    "lt" => '<',
                    "gt" => '>',
                    "amp" => '&',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => {
                        let code = if let Some(hex) = ent.strip_prefix("#x") {
                            u32::from_str_radix(hex, 16).ok()
                        } else if let Some(dec) = ent.strip_prefix('#') {
                            dec.parse::<u32>().ok()
                        } else {
                            return self.err(format!("the entity \"&{ent};\" is not defined"));
                        };
                        match code.and_then(char::from_u32).filter(|c| is_xml_char(*c)) {
                            Some(c) => c,
                            None => {
                                return self
                                    .err(format!("\"&{ent};\" is not a character XML can hold"));
                            }
                        }
                    }
                };
                out.push(ch);
                rest = &rest[end + 1..];
            } else {
                // Line ends and, in attributes, white space are normalised as
                // XML asks.
                let ch = match c {
                    '\r' => {
                        if rest[1..].starts_with('\n') {
                            rest = &rest[1..];
                        }
                        if attr { ' ' } else { '\n' }
                    }
                    '\t' | '\n' if attr => ' ',
                    c => c,
                };
                out.push(ch);
                rest = &rest[c.len_utf8()..];
            }
        }
        Ok(out)
    }
}

fn push_text(parent: &mut Element, text: String) {
    if text.is_empty() {
        return;
    }
    if let Some(Node::Text(last)) = parent.children.last_mut() {
        last.push_str(&text);
    } else {
        parent.children.push(Node::Text(text));
    }
}

/// Forgets the namespaces declared since there were `len` of them.
fn close<'a>(scopes: &mut Vec<&'a str>, bound: &mut HashMap<&'a str, Vec<Arc<str>>>, len: usize) {
    for prefix in scopes.drain(len..) {
        if let Some(b) = bound.get_mut(prefix) {
            b.pop();
        }
    }
}

/// Parses an XML part into its root element.
///
/// Only UTF-8 is accepted. A document type declaration is an error: none of
/// the formats this crate reads has one, and refusing it rules out entity
/// expansion and external entities.
pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Element> {
    limits.in_time()?;
    if bytes.len() as u64 > limits.max_xml_bytes {
        return Err(limit("bytes in an XML part", limits.max_xml_bytes));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(Error::Xml {
            message: "UTF-16 is not supported, only UTF-8".into(),
            offset: 0,
        });
    }
    let src = std::str::from_utf8(bytes).map_err(|e| Error::Xml {
        message: "the part is not valid UTF-8".into(),
        offset: e.valid_up_to(),
    })?;
    let src = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let empty: Arc<str> = Arc::from("");
    let xml_ns: Arc<str> = Arc::from(NS_XML);
    let mut r = Reader {
        src,
        pos: 0,
        limits,
        nodes: 0,
    };
    // Namespace declarations in scope: prefix and namespace. Elements on the
    // stack remember how long this list was before them.
    // What each prefix stands for is kept by prefix, the innermost last, so
    // that looking one up takes no longer the more there are.
    let mut scopes: Vec<&str> = Vec::new();
    let mut bound: HashMap<&str, Vec<Arc<str>>> = HashMap::new();
    let mut stack: Vec<(Element, usize)> = Vec::new();
    let mut root: Option<Element> = None;

    while r.pos < src.len() {
        let rest = r.rest();
        if let Some(after) = rest.strip_prefix('<') {
            if after.starts_with('?') {
                r.skip_past("?>", "a processing instruction")?;
            } else if after.starts_with("!--") {
                r.pos += 4;
                r.skip_past("-->", "a comment")?;
            } else if let Some(body) = after.strip_prefix("![CDATA[") {
                let Some((top, _)) = stack.last_mut() else {
                    return r.err("text outside the root element");
                };
                let Some(end) = body.find("]]>") else {
                    return r.err("a CDATA section is not closed");
                };
                if body[..end].chars().any(|c| !is_xml_char(c)) {
                    return r.err("a character XML cannot hold");
                }
                push_text(top, body[..end].replace("\r\n", "\n").replace('\r', "\n"));
                r.pos += 9 + end + 3;
                r.count_node()?;
            } else if after.starts_with('!') {
                return r.err("a document type declaration is not allowed");
            } else if after.starts_with('/') {
                r.pos += 2;
                let name = r.name()?;
                r.skip_ws();
                if !r.rest().starts_with('>') {
                    return r.err("'>' was expected");
                }
                r.pos += 1;
                let Some((el, scope_len)) = stack.pop() else {
                    return r.err(format!("</{name}> closes nothing"));
                };
                if el.name != name {
                    return r.err(format!("</{name}> closes <{}>", el.name));
                }
                close(&mut scopes, &mut bound, scope_len);
                match stack.last_mut() {
                    Some((parent, _)) => parent.children.push(Node::Element(el)),
                    None => root = Some(el),
                }
            } else {
                if root.is_some() {
                    return r.err("more than one root element");
                }
                if stack.len() >= limits.max_xml_depth {
                    return Err(limit(
                        "levels of nested XML elements",
                        limits.max_xml_depth as u64,
                    ));
                }
                r.count_node()?;
                r.pos += 1;
                let name = r.name()?;
                let scope_len = scopes.len();
                let mut raw_attrs: Vec<(&str, String)> = Vec::new();
                let mut many: HashSet<&str> = HashSet::new();
                let self_closing = loop {
                    let before = r.pos;
                    r.skip_ws();
                    let rest = r.rest();
                    if rest.starts_with("/>") {
                        r.pos += 2;
                        break true;
                    }
                    if rest.starts_with('>') {
                        r.pos += 1;
                        break false;
                    }
                    if rest.is_empty() {
                        return r.err("a tag is not closed");
                    }
                    if r.pos == before {
                        return r.err("white space was expected before an attribute");
                    }
                    let attr_name = r.name()?;
                    r.skip_ws();
                    if !r.rest().starts_with('=') {
                        return r.err("'=' was expected after an attribute name");
                    }
                    r.pos += 1;
                    r.skip_ws();
                    let quote = match r.rest().chars().next() {
                        Some(q @ ('"' | '\'')) => q,
                        _ => return r.err("an attribute value must be quoted"),
                    };
                    r.pos += 1;
                    let Some(len) = r.rest().find(quote) else {
                        return r.err("an attribute value is not closed");
                    };
                    let raw = &r.rest()[..len];
                    if raw.contains('<') {
                        return r.err("'<' in an attribute value");
                    }
                    if raw.chars().any(|c| !is_xml_char(c)) {
                        return r.err("a character XML cannot hold");
                    }
                    let value = r.unescape(raw, true)?;
                    r.pos += len + 1;
                    // A few are compared one by one, many by a set.
                    if raw_attrs.len() == 16 {
                        many.extend(raw_attrs.iter().map(|(n, _)| *n));
                    }
                    let twice = if raw_attrs.len() < 16 {
                        raw_attrs.iter().any(|(n, _)| *n == attr_name)
                    } else {
                        !many.insert(attr_name)
                    };
                    if twice {
                        return r.err(format!("the attribute \"{attr_name}\" appears twice"));
                    }
                    if raw_attrs.len() >= limits.max_xml_attrs {
                        return Err(limit(
                            "attributes on an XML element",
                            limits.max_xml_attrs as u64,
                        ));
                    }
                    raw_attrs.push((attr_name, value));
                };
                for (n, v) in &raw_attrs {
                    if *n == "xmlns" {
                        scopes.push("");
                        bound.entry("").or_default().push(Arc::from(v.as_str()));
                    } else if let Some(prefix) = n.strip_prefix("xmlns:") {
                        if v.is_empty() {
                            return r.err(format!("the prefix \"{prefix}\" is bound to nothing"));
                        }
                        scopes.push(prefix);
                        bound.entry(prefix).or_default().push(Arc::from(v.as_str()));
                    }
                }
                let lookup = |prefix: &str| -> Option<Arc<str>> {
                    if prefix == "xml" {
                        return Some(xml_ns.clone());
                    }
                    bound.get(prefix).and_then(|b| b.last()).cloned()
                };
                let ns = match name.split_once(':') {
                    Some((prefix, _)) => match lookup(prefix) {
                        Some(ns) => ns,
                        None => return r.err(format!("the prefix \"{prefix}\" is not declared")),
                    },
                    None => lookup("").unwrap_or_else(|| empty.clone()),
                };
                let mut attrs = Vec::with_capacity(raw_attrs.len());
                for (n, value) in raw_attrs {
                    let ns = match n.split_once(':') {
                        Some(("xmlns", _)) | None => None,
                        Some((prefix, _)) => match lookup(prefix) {
                            Some(ns) => Some(ns),
                            None => {
                                return r.err(format!("the prefix \"{prefix}\" is not declared"));
                            }
                        },
                    };
                    attrs.push(Attr {
                        name: n.to_owned(),
                        ns,
                        value,
                    });
                }
                let el = Element {
                    name: name.to_owned(),
                    ns,
                    attrs,
                    children: Vec::new(),
                };
                if self_closing {
                    close(&mut scopes, &mut bound, scope_len);
                    match stack.last_mut() {
                        Some((parent, _)) => parent.children.push(Node::Element(el)),
                        None => root = Some(el),
                    }
                } else {
                    stack.push((el, scope_len));
                }
            }
        } else {
            let len = rest.find('<').unwrap_or(rest.len());
            let raw = &rest[..len];
            match stack.last_mut() {
                Some((top, _)) => {
                    if raw.chars().any(|c| !is_xml_char(c)) {
                        return r.err("a character XML cannot hold");
                    }
                    let text = r.unescape(raw, false)?;
                    push_text(top, text);
                    r.count_node()?;
                }
                None => {
                    if !raw.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
                        return r.err("text outside the root element");
                    }
                }
            }
            r.pos += len;
        }
    }
    if let Some((el, _)) = stack.last() {
        return r.err(format!("<{}> is not closed", el.name));
    }
    match root {
        Some(root) => Ok(root),
        None => r.err("no root element"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_escapes_and_drops_what_xml_cannot_hold() {
        let mut w = XmlWriter::new();
        w.start("a")
            .attr("v", "\"<&>\n\u{0}\u{1}x")
            .text("a<b&c>\u{8}d\u{FFFF}")
            .end();
        assert_eq!(
            w.finish(),
            "<a v=\"&quot;&lt;&amp;&gt;&#10;x\">a&lt;b&amp;c&gt;d</a>"
        );
    }

    #[test]
    fn reader_round_trips_and_resolves_namespaces() {
        let src = r#"<?xml version="1.0"?><!-- c --><p:a xmlns:p="urn:p" xmlns="urn:d" p:x="1" y="&lt;&#65;&#x42;"><b/>t<![CDATA[<raw>]]><p:c> </p:c></p:a>"#;
        let root = parse(src.as_bytes(), &Limits::default()).unwrap();
        assert!(root.is("urn:p", "a"));
        assert_eq!(root.attr_ns("urn:p", "x"), Some("1"));
        assert_eq!(root.attr("y"), Some("<AB"));
        assert!(root.child("urn:d", "b").is_some());
        assert_eq!(root.text(), "t<raw> ");
        let again = parse(root.to_xml().as_bytes(), &Limits::default()).unwrap();
        assert_eq!(root, again);
    }

    #[test]
    fn reader_refuses_doctype_and_bad_input() {
        let l = Limits::default();
        for bad in [
            "<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>",
            "<a>&x;</a>",
            "<a><b></a></b>",
            "<a",
            "<a x=1/>",
            "<a x='1' x='2'/>",
            "<a/><b/>",
            "<p:a/>",
            "text",
            "",
            "<a>&#0;</a>",
            "<a b='<'/>",
        ] {
            assert!(parse(bad.as_bytes(), &l).is_err(), "{bad}");
        }
    }

    #[test]
    fn reader_stops_at_limits() {
        let deep = "<a>".repeat(300) + &"</a>".repeat(300);
        assert!(matches!(
            parse(deep.as_bytes(), &Limits::default()),
            Err(Error::Limit { .. })
        ));
        let limits = Limits {
            max_xml_nodes: 10,
            ..Limits::default()
        };
        let wide = format!("<a>{}</a>", "<b/>".repeat(20));
        assert!(matches!(
            parse(wide.as_bytes(), &limits),
            Err(Error::Limit { .. })
        ));
        let limits = Limits {
            max_xml_bytes: 5,
            ..Limits::default()
        };
        assert!(matches!(
            parse(b"<abcdef/>", &limits),
            Err(Error::Limit { .. })
        ));
    }

    #[test]
    fn many_prefixes_are_looked_up_soon() {
        let mut src = String::from("<r");
        for i in 0..200 {
            src.push_str(&format!(r#" xmlns:p{i}="urn:{i}""#));
        }
        src.push('>');
        src.push_str(&r#"<p0:a p0:b="1"/>"#.repeat(50_000));
        // What is declared inside holds inside only.
        src.push_str(r#"<p1:a xmlns:p1="urn:x"/><p1:a/></r>"#);
        let started = std::time::Instant::now();
        let root = parse(src.as_bytes(), &Limits::default()).unwrap();
        assert!(started.elapsed().as_secs() < 10);
        let last: Vec<&str> = root.elements().skip(50_000).map(|e| &*e.ns).collect();
        assert_eq!(last, ["urn:x", "urn:1"]);
        let mut twice = String::from("<r");
        for i in 0..40 {
            twice.push_str(&format!(r#" a{i}="""#));
        }
        let once = format!("{twice}/>");
        assert!(parse(once.as_bytes(), &Limits::default()).is_ok());
        for again in ["a3", "a39"] {
            let twice = format!(r#"{twice} {again}=""/>"#);
            assert!(
                parse(twice.as_bytes(), &Limits::default()).is_err(),
                "{again}"
            );
        }
    }
}
