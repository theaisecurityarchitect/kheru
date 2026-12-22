//! Checking SVG pictures before they go into a file.
//!
//! An SVG is a program's input, not just a drawing: it can load things,
//! link, run scripts and keep a reader busy for minutes. Only what draws is
//! let through, only with addresses that point into the picture itself. The
//! rules are those of Hieratic, so both take the same pictures.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::error::{Error, Limits, Result};
use crate::image;
use crate::xml::{self, Attr, Element};

/// The namespace of SVG.
pub(crate) const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// The namespace of links between elements.
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
/// The namespace of what every XML element may carry.
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// The elements of SVG that only draw. Everything else is refused: what
/// runs, what moves, what links, and what loads.
const SVG_ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "defs",
    "symbol",
    "use",
    "title",
    "desc",
    "metadata",
    "switch",
    "view",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textPath",
    "image",
    "style",
    "linearGradient",
    "radialGradient",
    "stop",
    "pattern",
    "clipPath",
    "mask",
    "marker",
    "filter",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
];

/// Namespaces of notes that drawing programs leave in their files. No
/// program that shows the picture acts on them.
const NOTE_NAMESPACES: &[&str] = &[
    "http://www.inkscape.org/namespaces/inkscape",
    "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://creativecommons.org/ns#",
    "http://web.resource.org/cc/",
    "http://purl.org/dc/elements/1.1/",
    "http://ns.adobe.com/",
    "adobe:ns:meta/",
    "http://www.openswatchbook.org/uri/2009/osb",
    "http://vectornator.io",
    "https://boxy-svg.com",
    "http://www.bohemiancoding.com/sketch/ns",
    "http://www.serif.com/",
    "http://www.figma.com/figma/ns",
];

pub(crate) fn is_note_namespace(uri: &str) -> bool {
    NOTE_NAMESPACES
        .iter()
        .any(|n| uri == *n || (n.ends_with('/') && uri.starts_with(n)))
}

/// Checks text that a program may read as CSS or as an address: nothing
/// in it may load or run anything. `sheet` says that it is a whole style
/// sheet and not one value, `note` that it is a note of a drawing program,
/// where paths of files are common.
fn value_is_safe(value: &str, sheet: bool, note: bool) -> std::result::Result<(), String> {
    // No program that shows the picture acts on notes of another: a name
    // such as "Image (1).svg" is no call.
    if note {
        return Ok(());
    }
    // The white space and control characters of ASCII are passed over
    // when an address is read, so they are taken out before looking.
    // Other white space is not: it would be part of the address. Comments
    // stay in as well: inside a text or an address they are no comments,
    // and telling the two apart is the work of a whole CSS reader.
    let text: String = value
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && !c.is_ascii_control())
        .collect::<String>()
        .to_lowercase();
    let loads = || {
        Err("the SVG loads or runs something; only references to its own parts, as \"url(#…)\", are allowed".to_owned())
    };
    for word in [
        "javascript:",
        "vbscript:",
        "livescript:",
        "image-set(",
        "image(",
        "src(",
        "element(",
        "filter('",
        "filter(\"",
        "cross-fade(",
        "expression(",
        "-moz-binding",
        "behavior:",
        "@import",
    ] {
        if text.contains(word) {
            return loads();
        }
    }
    let mut rest = text.as_str();
    while let Some(at) = rest.find("url(") {
        rest = &rest[at + 4..];
        // At most one quote stands before the name.
        let name = rest.strip_prefix(['\'', '"']).unwrap_or(rest);
        if !name.starts_with('#') {
            return loads();
        }
    }
    if sheet && without_comments(value).contains(['\\', '@']) {
        return Err(
            "the style sheet of the SVG has a backslash or an \"@\" rule; such sheets can hide what they load and are refused"
                .into(),
        );
    }
    if !sheet && text.contains('\\') {
        return Err(
            "an attribute of the SVG has a backslash; such values can hide what they load and are refused"
                .into(),
        );
    }
    Ok(())
}

/// A style sheet without its comments. Holds up to the first backslash
/// outside of one, after which a sheet is refused anyway.
pub(crate) fn without_comments(sheet: &str) -> String {
    let mut out = String::with_capacity(sheet.len());
    let mut quote: Option<char> = None;
    let mut chars = sheet.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q || matches!(c, '\n' | '\r' | '\x0C') {
                    quote = None;
                }
            }
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '/' && chars.peek() == Some(&'*') => {
                chars.next();
                let mut before = ' ';
                for c in chars.by_ref() {
                    if before == '*' && c == '/' {
                        break;
                    }
                    before = c;
                }
                out.push(' ');
                continue;
            }
            None => {}
        }
        out.push(c);
    }
    out
}

/// Checks that an address inside an SVG carries a bitmap along, and one of
/// a size that can be shown.
fn bitmap_is_safe(value: &str, max_side: u32) -> std::result::Result<bool, String> {
    let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let Some((head, body)) = value.split_once(',') else {
        return Ok(false);
    };
    if !matches!(
        head.to_ascii_lowercase().as_str(),
        "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/gif;base64"
    ) {
        return Ok(false);
    }
    let data = image::base64(body).ok_or("a picture inside the SVG is not valid base64")?;
    match image::bitmap(&data, max_side) {
        Ok(info) if info.format != image::Format::Bmp => Ok(true),
        Ok(_) => Err("a picture inside the SVG is not the PNG, JPEG or GIF it says it is".into()),
        Err(e) => Err(format!("a picture inside the SVG cannot be used: {e}")),
    }
}

/// Checks an SVG and tells its width and height in CSS pixels.
///
/// Refuses what could reach outside the file or run, and what would take a
/// reader very long to draw. Bitmaps it carries have at most `max_side`
/// pixels along a side.
pub fn check(data: &[u8], max_side: u32, limits: &Limits) -> Result<(f64, f64)> {
    look(data, max_side, limits).map_err(|e| match e {
        Refused::Said(why) => Error::Invalid(why),
        Refused::Xml(e) => e,
    })
}

/// The encoding an XML declaration names, in small letters; empty if it
/// names none. `None` if it is no declaration.
fn encoding_of(inner: &str) -> Option<String> {
    let mut rest = inner;
    let mut take = |name: &str| -> Option<Option<String>> {
        let t = rest.trim_start();
        let Some(after) = t.strip_prefix(name) else {
            return Some(None);
        };
        if t.len() == rest.len() {
            return None;
        }
        let after = after.trim_start().strip_prefix('=')?.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, next) = after[1..].split_once(quote)?;
        rest = next;
        Some(Some(value.to_ascii_lowercase()))
    };
    let version = take("version")??;
    let encoding = take("encoding")?.unwrap_or_default();
    let alone = take("standalone")?.unwrap_or_else(|| "no".to_owned());
    (version.starts_with("1.") && matches!(alone.as_str(), "yes" | "no") && rest.trim().is_empty())
        .then_some(encoding)
}

enum Refused {
    Said(String),
    Xml(Error),
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self::Said(why)
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Self::Said(why.to_owned())
    }
}

fn look(data: &[u8], max_side: u32, limits: &Limits) -> std::result::Result<(f64, f64), Refused> {
    if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) || data.contains(&0) {
        return Err("the SVG must be stored as UTF-8".into());
    }
    // Instructions to the program that reads the file can name style
    // sheets, and the reader below passes them over: look for them here.
    let body = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let mut after = body;
    if after.starts_with(b"<?xml") && after.get(5).is_some_and(u8::is_ascii_whitespace) {
        let end = after
            .windows(2)
            .position(|w| w == b"?>")
            .ok_or("the SVG cannot be read: its first line does not end")?;
        let declaration = String::from_utf8_lossy(&after[5..end]);
        let encoding = encoding_of(&declaration)
            .ok_or("the SVG cannot be read: its first line is not a valid \"<?xml …?>\"")?;
        let plain = matches!(encoding.as_str(), "us-ascii" | "ascii");
        if !(plain || matches!(encoding.as_str(), "" | "utf-8" | "utf8"))
            || plain && !data.is_ascii()
        {
            return Err("the SVG must be stored as UTF-8".into());
        }
        after = &after[end + 2..];
    } else if after.trim_ascii_start().starts_with(b"<?xml ") {
        return Err("the SVG cannot be read: something stands before its \"<?xml …?>\"".into());
    }
    // The packets Adobe programs wrap their notes in say nothing to a
    // program that shows the picture.
    let instruction = after
        .windows(2)
        .enumerate()
        .any(|(i, w)| w == b"<?" && !after[i + 2..].starts_with(b"xpacket"));
    if instruction {
        return Err(
            "the SVG holds a processing instruction (\"<?…?>\"); such pictures can load style sheets and are refused"
                .into(),
        );
    }
    let limits = Limits {
        max_xml_depth: limits.max_xml_depth.min(128),
        max_xml_nodes: limits.max_xml_nodes.min(500_000),
        max_xml_attrs: limits.max_xml_attrs.min(256),
        ..limits.clone()
    };
    let root = xml::parse(data, &limits).map_err(|e| match &e {
        Error::Xml { message, .. } if message.contains("document type") => Refused::Said(format!(
            "the SVG cannot be read: {message}; remove the \"<!DOCTYPE …>\" line"
        )),
        Error::Xml { .. } => Refused::Said(format!("the SVG cannot be read: {e}")),
        _ => Refused::Xml(e),
    })?;
    if root.local() != "svg" {
        return Err("the picture is not PNG, JPEG, GIF, BMP or SVG".into());
    }
    if &*root.ns != SVG_NS {
        return Err(format!(
            "the SVG does not say that it is one; its first element needs xmlns=\"{SVG_NS}\""
        )
        .into());
    }

    // Walk every element without recursion. What each one stands for when
    // it is drawn is counted afterwards.
    let mut picture = Picture {
        room: data.len(),
        ..Picture::default()
    };
    let mut stack = vec![(&root, usize::MAX)];
    while let Some((e, around)) = stack.pop() {
        let name = e.local();
        let drawing = &*e.ns == SVG_NS;
        if drawing {
            element_is_safe(e)?;
        } else if !is_note_namespace(&e.ns) {
            return Err(format!(
                "the SVG has a <{}> element that is not SVG; such content is refused",
                short(&e.name)
            )
            .into());
        }
        for a in &e.attrs {
            if a.name == "xmlns" || a.name.starts_with("xmlns:") {
                continue;
            }
            attribute_is_safe(a, name, drawing, max_side)?;
        }
        if drawing && name == "style" {
            value_is_safe(&e.text(), true, false)?;
        }
        let own = picture.add(e, around, drawing)?;
        stack.extend(e.elements().map(|child| (child, own)));
    }
    picture.add_up()?;
    size(&root).ok_or_else(|| {
        "the SVG does not say how large it is; give its first element a viewBox, or width and height"
            .into()
    })
}

fn short(name: &str) -> String {
    name.chars().take(40).collect()
}

fn element_is_safe(e: &Element) -> std::result::Result<(), String> {
    let name = e.local();
    if !SVG_ELEMENTS.contains(&name) {
        let shown = short(&e.name);
        let acts = matches!(
            name,
            "script"
                | "a"
                | "set"
                | "animate"
                | "animateMotion"
                | "animateTransform"
                | "animateColor"
                | "mpath"
                | "discard"
                | "foreignObject"
                | "handler"
                | "listener"
                | "iframe"
                | "audio"
                | "video"
                | "font-face-uri"
                | "cursor"
        );
        return Err(if acts {
            format!(
                "the SVG has a <{shown}> element; only elements that draw are accepted, nothing that runs, moves, links or loads"
            )
        } else {
            format!(
                "the SVG has a <{shown}> element, which is not among the drawing elements that are let through; save the picture as plain SVG, with text turned into outlines"
            )
        });
    }
    if name == "filter" || name.starts_with("fe") {
        // A filter is worked out for every dot of its area.
        for (key, most) in [
            ("width", 10_000.0),
            ("height", 10_000.0),
            ("filterRes", 10_000.0),
            ("numOctaves", 16.0),
            ("stdDeviation", 1_000.0),
            ("radius", 1_000.0),
            ("order", 32.0),
        ] {
            let large = e.attr(key).is_some_and(|v| {
                v.split([' ', ',', '\t', '\n', '\r']).any(|part| {
                    let number: String = part
                        .chars()
                        .take_while(|c| {
                            c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')
                        })
                        .collect();
                    number
                        .parse::<f64>()
                        .is_ok_and(|n| !(-most..=most).contains(&n))
                })
            });
            if large {
                return Err(format!(
                    "a filter of the SVG asks for too much work (\"{key}\" is more than {most})"
                ));
            }
        }
    }
    Ok(())
}

fn attribute_is_safe(
    a: &Attr,
    element: &str,
    drawing: bool,
    max_side: u32,
) -> std::result::Result<(), String> {
    let local = a.name.rsplit_once(':').map_or(a.name.as_str(), |(_, l)| l);
    let of = a.ns.as_deref().unwrap_or_default();
    let note = is_note_namespace(of);
    if of == XML_NS {
        if !matches!(local, "space" | "lang" | "id") {
            return Err(format!(
                "the SVG has the attribute \"{}\", which can turn its addresses outward; such pictures are refused",
                short(&a.name)
            ));
        }
    } else if !(of.is_empty() || of == XLINK_NS || of == SVG_NS || note) {
        return Err(format!(
            "the SVG has the attribute \"{}\" that is not SVG; such content is refused",
            short(&a.name)
        ));
    }
    let lower = local.to_ascii_lowercase();
    // A bare "on" runs nothing either, but whatever begins so is refused,
    // without asking which names a program takes for events.
    if drawing && !note && lower.starts_with("on") {
        return Err(format!(
            "the SVG has the event handler \"{}\"; pictures that can run something are refused",
            short(&a.name)
        ));
    }
    let address = a
        .value
        .trim_start_matches(|c: char| c.is_ascii_whitespace());
    if matches!(lower.as_str(), "href" | "src") && !address.starts_with('#') {
        let carries = drawing && matches!(element, "image" | "feImage");
        if carries && bitmap_is_safe(&a.value, max_side)? {
            return Ok(());
        }
        return Err(
            "the SVG points at an address outside itself; only \"#…\" is allowed, and in <image> a PNG, JPEG or GIF as a \"data:\" address"
                .into(),
        );
    }
    // Names and descriptions are read by nobody as a style or as an address.
    let words = matches!(lower.as_str(), "id" | "class" | "lang")
        || lower.starts_with("aria-")
        || lower.starts_with("data-");
    if words {
        Ok(())
    } else {
        value_is_safe(&a.value, false, note)
    }
}

/// How often a part that is referred to is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Times {
    /// Once: what is used, a mask, a filter.
    Once,
    /// For every element below: a fill or line, which is handed down.
    Below,
    /// For every corner of every line below: a marker.
    Corners,
}

/// What the elements of a picture use of each other.
#[derive(Default)]
struct Picture {
    /// For each element the one around it, which comes before it.
    around: Vec<usize>,
    /// The corners of the line each element draws.
    corners: Vec<u64>,
    /// Who refers to which name.
    refs: Vec<(usize, usize, Times)>,
    /// A number for every name.
    names: HashMap<String, usize>,
    /// The elements with an id: the number of the name, and the element.
    /// An id that is there twice stands for the heavier one, as programs
    /// do not agree which of them counts.
    ids: Vec<(usize, usize)>,
    /// What rules of style sheets refer to, by ".class", "#id", tag or "*".
    rules: HashMap<String, BTreeSet<(usize, Times)>>,
    /// What rules can be about, for each element: classes, id and tag.
    keys: Vec<(usize, String)>,
    /// How many bytes of names may still be read. No honest picture has
    /// more in its names than in all of it; names that are not closed lie
    /// one inside the other, and would come to far more.
    room: usize,
    /// How many references the rules of all style sheets have noted, each
    /// for every key its rule is about.
    ruled: usize,
}

/// More references than this are not followed.
const MAX_REFS: usize = 2_000_000;

impl Picture {
    fn name(&mut self, name: &str) -> std::result::Result<usize, String> {
        self.room = self.room.checked_sub(name.len()).ok_or(TOO_MANY)?;
        let next = self.names.len();
        Ok(match self.names.get(name) {
            Some(n) => *n,
            None => {
                self.names.insert(name.to_owned(), next);
                next
            }
        })
    }

    /// The parts a value refers to with `url(#…)`. `property` is the name
    /// of the attribute, unless the value is a list of properties itself.
    fn refs_in(
        &mut self,
        value: &str,
        property: Option<&str>,
    ) -> std::result::Result<Vec<(usize, Times)>, String> {
        let mut out: Vec<(usize, Times)> = Vec::new();
        let mut known = HashSet::new();
        let lower = value.to_ascii_lowercase();
        // An attribute is one property. A list is read property by
        // property, so that the name of each is looked for once, however
        // many references follow it.
        let parts = if property.is_some() { 1 } else { usize::MAX };
        let mut next = 0;
        for part in lower.splitn(parts, [';', '{']) {
            let begin = next;
            next += part.len() + 1;
            // The name ends at the colon, and before the first reference
            // where the colon is missing.
            let of = property.map_or_else(
                || {
                    let name = part.split(':').next().unwrap_or_default();
                    let name = name.split("url").next().unwrap_or_default();
                    name.trim().to_owned()
                },
                str::to_ascii_lowercase,
            );
            let times = match of.as_str() {
                "fill" | "stroke" => Times::Below,
                p if p.starts_with("marker") => Times::Corners,
                _ => Times::Once,
            };
            let mut from = 0;
            while let Some(at) = part[from..].find("url") {
                let start = from + at + 3;
                from = start;
                let Some(inner) = value[begin + start..].trim_start().strip_prefix('(') else {
                    continue;
                };
                let inner = inner
                    .trim_start()
                    .trim_start_matches(['\'', '"'])
                    .trim_start();
                let Some(name) = inner.strip_prefix('#') else {
                    continue;
                };
                let end = name.find(['\'', '"', ')']).unwrap_or(name.len());
                let name = name[..end].trim();
                let pair = (self.name(plain_name(name)?)?, times);
                if known.insert(pair) {
                    out.push(pair);
                }
                if out.len() > 10_000 {
                    return Err(TOO_MANY.into());
                }
            }
        }
        Ok(out)
    }

    /// Notes an element. Returns its number.
    fn add(
        &mut self,
        e: &Element,
        around: usize,
        drawing: bool,
    ) -> std::result::Result<usize, String> {
        let own = self.around.len();
        self.around.push(around);
        self.corners.push(0);
        if !drawing {
            return Ok(own);
        }
        let mut href: Option<&str> = None;
        for a in &e.attrs {
            let local = a.name.rsplit_once(':').map_or(a.name.as_str(), |(_, l)| l);
            match (a.ns.as_deref(), local) {
                (None | Some(XML_NS), "id") => {
                    let n = self.name(a.value.trim())?;
                    self.ids.push((n, own));
                    self.keys.push((own, format!("#{}", a.value.trim())));
                }
                (None | Some(XLINK_NS | SVG_NS), "href") => {
                    let to = a.value.trim();
                    if href.is_some_and(|h| h != to) {
                        return Err("an element of the SVG points at two things at once".into());
                    }
                    href = Some(to);
                    if let Some(name) = to.strip_prefix('#') {
                        let n = self.name(plain_name(name)?)?;
                        self.refs.push((own, n, Times::Once));
                    }
                }
                (None, "class") => {
                    for class in a.value.split_ascii_whitespace() {
                        self.keys.push((own, format!(".{class}")));
                    }
                }
                (None, "d" | "points") => {
                    // Every number may be a corner.
                    let mut inside = false;
                    for c in a.value.bytes() {
                        let digit = c.is_ascii_digit();
                        self.corners[own] += u64::from(digit && !inside);
                        inside = digit || inside && c == b'.';
                    }
                }
                (None, name) => {
                    let of = (name != "style").then_some(name);
                    for (n, times) in self.refs_in(&a.value, of)? {
                        self.refs.push((own, n, times));
                    }
                }
                _ => {}
            }
        }
        if e.local() == "style" {
            self.sheet(&e.text())?;
        }
        self.keys.push((own, e.local().to_owned()));
        if self.refs.len() > MAX_REFS || self.keys.len() > MAX_REFS {
            return Err(TOO_MANY.into());
        }
        Ok(own)
    }

    /// Notes what the rules of a style sheet refer to.
    fn sheet(&mut self, text: &str) -> std::result::Result<(), String> {
        for rule in without_comments(text).split('}') {
            let (selectors, body) = rule.split_once('{').unwrap_or(("*", rule));
            let refs = self.refs_in(body, None)?;
            if refs.is_empty() {
                continue;
            }
            // Each key once, however often the rule names it.
            let mut keys = BTreeSet::new();
            for selector in selectors.split(',') {
                // What the rule is about is the last part of its selector.
                let last = selector
                    .trim()
                    .rsplit([' ', '\t', '\n', '\r', '>', '+', '~'])
                    .next()
                    .unwrap_or_default();
                keys.insert(
                    if last.contains(['[', ']', ':', '(', ')', '|']) || last.is_empty() {
                        "*"
                    } else if let Some(at) = last.find(['.', '#']) {
                        let end = last[at + 1..]
                            .find(['.', '#'])
                            .map_or(last.len(), |i| at + 1 + i);
                        &last[at..end]
                    } else {
                        last
                    },
                );
            }
            for key in keys {
                // Many keys with many references each are more than is
                // noted, also when no key alone has too many.
                self.ruled += refs.len();
                if self.ruled > MAX_REFS {
                    return Err(TOO_MANY.into());
                }
                let known = self.rules.entry(key.to_owned()).or_default();
                known.extend(&refs);
                if known.len() > 10_000 {
                    return Err(TOO_MANY.into());
                }
            }
        }
        Ok(())
    }

    /// Adds up what the picture comes to.
    ///
    /// A few elements that use each other can stand for more shapes than
    /// any program can draw. Every element counts itself, what is inside
    /// it, and what it uses, as often as that is drawn. Children come after
    /// their parents, so one pass from the end sums up a tree; uses of what
    /// comes later need further passes.
    fn add_up(mut self) -> std::result::Result<(), String> {
        const MAX_DRAWN: u64 = 5_000_000;
        if !self.rules.is_empty() {
            let all = self.rules.get("*").cloned().unwrap_or_default();
            for (own, key) in &self.keys {
                // The tag is the one key every element has once.
                let tag = !key.starts_with(['.', '#']);
                let of = self.rules.get(key).into_iter().flatten();
                for (n, times) in of.chain(all.iter().filter(|_| tag)) {
                    self.refs.push((*own, *n, *times));
                }
                if self.refs.len() > MAX_REFS {
                    return Err(TOO_MANY.into());
                }
            }
        }
        let count = self.around.len();
        let mut below: Vec<u64> = vec![1; count];
        let mut corners = std::mem::take(&mut self.corners);
        for i in (0..count).rev() {
            let around = self.around[i];
            if around != usize::MAX {
                below[around] += below[i];
                corners[around] += corners[i];
            }
        }
        let mut refs: Vec<Vec<(usize, u64)>> = vec![Vec::new(); count];
        for (own, n, times) in &self.refs {
            let times = match times {
                Times::Once => 1,
                Times::Below => below[*own],
                Times::Corners => corners[*own],
            };
            refs[*own].push((*n, times));
        }
        let mut weight: Vec<u64> = vec![0; self.names.len()];
        for _ in 0..48 {
            let mut each: Vec<u64> = vec![1; count];
            for i in (0..count).rev() {
                for (n, times) in &refs[i] {
                    each[i] = each[i].saturating_add(weight[*n].saturating_mul(*times));
                }
                if each[i] > MAX_DRAWN {
                    return Err(
                        "the SVG uses its own parts over and over and comes to more shapes than can be drawn"
                            .into(),
                    );
                }
                let around = self.around[i];
                if around != usize::MAX {
                    each[around] = each[around].saturating_add(each[i]);
                }
            }
            let mut next: Vec<u64> = vec![0; self.names.len()];
            for (n, own) in &self.ids {
                next[*n] = next[*n].max(each[*own]);
            }
            if next == weight {
                return Ok(());
            }
            weight = next;
        }
        Err("the parts of the SVG use each other in a circle, or too deeply".into())
    }
}

const TOO_MANY: &str = "the SVG refers to its own parts too often";

/// A name as it stands after the "#" of an address.
fn plain_name(name: &str) -> std::result::Result<&str, String> {
    if name.contains('%') {
        return Err("the SVG hides a name behind \"%\" signs; write the name as it is".into());
    }
    Ok(name)
}

/// A length of an SVG attribute in CSS pixels. Shares and unknown units
/// give `None`.
fn length(s: &str) -> Option<f64> {
    let t = s.trim();
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(t.len());
    // "em" and "ex" start with a letter that may stand in a number.
    let split = if t[..split].ends_with(['e', 'E']) {
        split - 1
    } else {
        split
    };
    let (number, unit) = t.split_at(split);
    let factor = match unit.trim() {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        _ => return None,
    };
    let v = number.parse::<f64>().ok()? * factor;
    (v.is_finite() && v > 0.0).then_some(v)
}

fn size(root: &Element) -> Option<(f64, f64)> {
    let view = root.attr("viewBox").and_then(|v| {
        let n: Vec<Option<f64>> = v
            .split([' ', ',', '\t', '\n', '\r'])
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().ok())
            .collect();
        match n[..] {
            [Some(_), Some(_), Some(w), Some(h)]
                if w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite() =>
            {
                Some((w, h))
            }
            _ => None,
        }
    });
    let (w, h) = (
        root.attr("width").and_then(length),
        root.attr("height").and_then(length),
    );
    match (w, h, view) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some((vw, vh))) => Some((w, w * vh / vw)),
        (None, Some(h), Some((vw, vh))) => Some((h * vw / vh, h)),
        (None, None, view) => view,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(data: &[u8]) -> std::result::Result<(f64, f64), String> {
        check(data, 16_384, &Limits::default()).map_err(|e| e.to_string())
    }

    #[test]
    fn svg_size_and_what_is_refused() {
        let ok = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><use href="#a"/><rect id="a" fill="url(#g)"/></svg>"##;
        assert_eq!(probe(ok).unwrap(), (200.0, 100.0));
        let sized = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2in" height="10mm"/>"#;
        let (w, h) = probe(sized).unwrap();
        assert!((w - 192.0).abs() < 1e-9 && (h - 37.795).abs() < 0.001);
        const NS: &str = r#"xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1""#;
        for bad in [
            format!("<svg {NS}><script>alert(1)</script></svg>"),
            format!(r#"<svg {NS} onload="x()"/>"#),
            format!(r#"<svg {NS}><circle on="20"/></svg>"#),
            format!(r#"<svg {NS}><image href="https://example.org/a.png"/></svg>"#),
            format!(
                r#"<svg {NS}><image xlink:href="file:///etc/passwd" xmlns:xlink="http://www.w3.org/1999/xlink"/></svg>"#
            ),
            format!(r#"<svg {NS}><rect fill="url(https://example.org/x)"/></svg>"#),
            format!("<svg {NS}><style>@import url(x.css);</style></svg>"),
            format!("<svg {NS}><foreignObject/></svg>"),
            format!(r#"<svg {NS}><a href="javascript:x()"/></svg>"#),
            format!(r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg {NS}/>"#),
            r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#.to_owned(),
            // It has to say that it is SVG.
            r#"<svg viewBox="0 0 1 1"/>"#.to_owned(),
            "<html/>".to_owned(),
        ] {
            assert!(probe(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    /// What a review of Hieratic got through its first check.
    #[test]
    fn svg_lets_only_drawing_through() {
        const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:h="http://www.w3.org/1999/xhtml" xmlns:xi="http://www.w3.org/2001/XInclude" viewBox="0 0 9 9">"#;
        let refused = [
            // Addresses turned outward, or set by an animation.
            r##"<g xml:base="http://evil.example/"><image href="#x.png"/></g>"##,
            r##"<a><set attributeName="href" to="http://evil.example/"/></a>"##,
            r##"<image><animate attributeName="href" values="http://evil.example/a;b"/></image>"##,
            r##"<set attributeName="href" to="java&#9;script:alert(1)"/>"##,
            r##"<rect fill="java&#9;script:alert(1)"/>"##,
            // A second address behind an allowed one.
            r##"<rect style="fill:url(#g); background:url(http://evil.example/)"/>"##,
            r##"<rect fill="url(#g) url(http://evil.example/)"/>"##,
            r##"<rect style="fill:url(#g)/**/;x:url(http://evil.example/)"/>"##,
            // Escapes of style sheets.
            r##"<style>@\69mport "http://evil.example/";</style>"##,
            r##"<style>a{fill:u\72l(http://evil.example/)}</style>"##,
            r##"<rect style="fill:u\72l(http://evil.example/)"/>"##,
            // Addresses without url(.
            r##"<style>a{background:image-set("http://evil.example/" 1x)}</style>"##,
            r##"<rect style="background:image-set('http://evil.example/' 1x)"/>"##,
            r##"<style>@font-face{font-family:x;src:src("http://evil.example/")}</style>"##,
            r##"<style>@media print{a{fill:red}}</style>"##,
            // Content that is not SVG.
            r##"<h:img srcset="http://evil.example/ 1x"/>"##,
            r##"<h:video poster="http://evil.example/"/>"##,
            r##"<h:meta http-equiv="refresh" content="0;url=http://evil.example/"/>"##,
            r##"<h:iframe srcdoc="x"/>"##,
            r##"<xi:include xpointer="x"/>"##,
            r##"<x xmlns="urn:unknown"/>"##,
            r##"<rect h:onclick="x()"/>"##,
            // Links, and pictures inside pictures.
            r##"<a href="data:image/svg+xml;base64,PHN2Zy8+"><rect/></a>"##,
            r##"<image href="data:image/svg+xml,%3Csvg%3E%3Cscript/%3E%3C/svg%3E"/>"##,
            r##"<use href="other.svg#a"/>"##,
            r##"<feImage href="//evil.example/a.png"/>"##,
            r##"<SCRIPT/>"##,
        ];
        for body in refused {
            let svg = format!("{HEAD}{body}</svg>");
            assert!(probe(svg.as_bytes()).is_err(), "{body}");
        }
        const PLAIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>"#;
        for whole in [
            format!(
                r#"<?xml version="1.0"?><?xml-stylesheet href="http://evil.example/x.css"?>{PLAIN}"#
            ),
            format!(r#"<?xml version="1.0" encoding="UTF-7"?>{PLAIN}"#),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><?x y?></svg>"#.to_owned(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 abc 10 20"/>"#.to_owned(),
        ] {
            assert!(probe(whole.as_bytes()).is_err(), "{whole}");
        }
        let doctype = probe(
            format!(r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd">{PLAIN}"#).as_bytes(),
        )
        .unwrap_err();
        assert!(doctype.contains("remove the \"<!DOCTYPE"), "{doctype}");
        let utf16 = probe(b"\xFF\xFE<\0s\0v\0g\0/\0>\0").unwrap_err();
        assert!(utf16.contains("UTF-8"), "{utf16}");
        // What drawing programs write stays welcome.
        let accepted = [
            r##"<defs><linearGradient id="g"><stop offset="0"/></linearGradient></defs><style>.a{fill:url(#g)} /* note */</style><rect class="a"/>"##,
            r##"<rect fill="url('#g')" style="stroke:url( #g )"/>"##,
            r##"<image href="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"/>"##,
            r##"<style>.a{fill:red} /* me@example.org, C:\x */</style>"##,
            r##"<g xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" sodipodi:docname="Image (1).svg"/>"##,
            r##"<rect filter="url(#f)"/><text font-family="'A', serif">x</text>"##,
            r##"<text font-family="online, Arial">only one</text><title>on the web</title>"##,
            r##"<metadata><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/></metadata>"##,
            r##"<sodipodi:namedview xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" onlyinkscape="1"/>"##,
            r##"<g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:export-filename="C:\Users\me\x.png" xml:space="preserve"/>"##,
            r##"<use xlink:href="#a"/><filter><feGaussianBlur stdDeviation="2"/></filter>"##,
        ];
        for body in accepted {
            let svg = format!("{HEAD}{body}</svg>");
            let found = probe(svg.as_bytes());
            assert!(found.is_ok(), "{body}: {found:?}");
        }
        // White space before the picture, however much.
        let mut spaced = vec![b' '; 5000];
        spaced.extend_from_slice(PLAIN.replace("0 0 1 1", "0 0 3 2").as_bytes());
        assert_eq!(probe(&spaced).unwrap(), (3.0, 2.0));
    }

    #[test]
    fn what_a_later_review_of_hieratic_found() {
        const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 9 9">"#;
        let bomb = |word: &str| {
            let mut bomb = String::from(r##"<defs><g id="a0"><rect width="1" height="1"/></g>"##);
            for i in 1..=10 {
                bomb.push_str(&format!(r##"<g id="a{i}">"##));
                for _ in 0..10 {
                    bomb.push_str(&format!(r##"<use {word}="#a{}"/>"##, i - 1));
                }
                bomb.push_str("</g>");
            }
            bomb.push_str(&format!(r##"</defs><use {word}="#a10"/>"##));
            bomb
        };
        let refused = [
            // A comment of a style sheet must not hide an address. (Inside
            // a word, as in "u/**/rl(", it parts the word in two, and what
            // is left is no address to any reader of style sheets.)
            r##"<style>a{fill:url(/**/http://evil.example/)}</style>"##.to_owned(),
            r##"<style>/*</style><rect fill="red"/><style>*/@import "http://evil.example/";</style>"##.to_owned(),
            r##"<rect style="fill:url(/*x*/http://evil.example/)"/>"##.to_owned(),
            // Only plain blanks are passed over in front of "#".
            "<rect fill=\"url(\u{a0}#g)\"/>".to_owned(),
            "<rect fill=\"url(\u{2003}#g)\"/>".to_owned(),
            "<rect fill=\"url(\u{feff}#g)\"/>".to_owned(),
            // And one quotation mark at most.
            r##"<rect fill="url(''#g)"/>"##.to_owned(),
            r##"<rect fill="url('&quot;#g)"/>"##.to_owned(),
            // A filter over a huge area keeps a reader busy for minutes.
            r##"<filter id="f" width="100000" height="100000"><feGaussianBlur stdDeviation="9"/></filter>"##.to_owned(),
            // Shapes that draw each other ten times, ten deep.
            bomb("href"),
            bomb("xlink:href"),
        ];
        for body in &refused {
            let svg = format!("{HEAD}{body}</svg>");
            assert!(
                probe(svg.as_bytes()).is_err(),
                "{}",
                &body[..body.len().min(200)]
            );
        }
        let taken = [
            // What looks like a comment or an address in plain text is text.
            r##"<text>/* a note */ see http://example.org/ and url(x)</text>"##.to_owned(),
            r##"<title>javascript: the good parts</title>"##.to_owned(),
            // Names are not addresses.
            r##"<rect id="http-x" class="url(x) javascript:" data-src="http://example.org/" aria-label="see http://example.org/"/>"##.to_owned(),
            // A few shapes drawn again and again are fine.
            r##"<defs><g id="leaf"><rect width="1" height="1"/></g></defs><use href="#leaf"/><use href="#leaf"/><use xlink:href="#leaf"/>"##.to_owned(),
            r##"<filter id="f" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="2"/></filter>"##.to_owned(),
            // The same namespace said again on every element is one namespace.
            (0..400)
                .map(|_| r#"<g xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"/>"#)
                .collect(),
        ];
        for body in &taken {
            let svg = format!("{HEAD}{body}</svg>");
            if let Err(e) = probe(svg.as_bytes()) {
                panic!("{e}: {}", &body[..body.len().min(200)]);
            }
        }
        const PLAIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>"#;
        for start in [
            r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#,
            r#"<?xml version="1.0" standalone="yes"?>"#,
            r#"<?xml version='1.0' encoding='utf-8' standalone='no' ?>"#,
            r#"<?xml version="1.0" encoding="US-ASCII"?>"#,
            "<?xml version=\"1.0\"?>\n<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><?xpacket end=\"w\"?>",
            "<!-- made by hand -->\n",
        ] {
            let svg = format!("{start}{PLAIN}");
            if let Err(e) = probe(svg.as_bytes()) {
                panic!("{e}: {start}");
            }
        }
        for start in [
            r#"<?xml version="1.0" encoding="UTF-16"?>"#,
            r#"<?xml version="1.0" encoding="ISO-8859-1" standalone="no"?>"#,
            r#"<?xml version="1.0" standalone="no" encoding="UTF-7"?>"#,
            r#"<?xml version="1.0"?><?run x?>"#,
        ] {
            let svg = format!("{start}{PLAIN}");
            assert!(probe(svg.as_bytes()).is_err(), "{start}");
        }
        // Which of the two it is, is said.
        let runs = probe(format!("{HEAD}<script/></svg>").as_bytes()).unwrap_err();
        assert!(runs.contains("nothing that runs"), "{runs}");
        let unknown = probe(format!("{HEAD}<flowRoot/></svg>").as_bytes()).unwrap_err();
        assert!(unknown.contains("turned into outlines"), "{unknown}");
    }

    #[test]
    fn what_a_review_of_kheru_found() {
        let whole = |body: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 9 9">{body}</svg>"#
            )
        };
        // Four levels of eighty: 40 million shapes.
        let levels = |part: &dyn Fn(usize, &str) -> String| {
            let mut body = part(0, "<rect/>");
            for i in 1..=4 {
                let uses = format!(r##"<use href="#a{}"/>"##, i - 1).repeat(80);
                body.push_str(&part(i, &uses));
            }
            body + r##"<use href="#a4"/>"##
        };
        let rects = "<rect/>".repeat(3000);
        let refused = [
            levels(&|i, inner| format!(r#"<g id="a{i}">{inner}</g>"#)),
            levels(&|i, inner| format!(r#"<g xml:id="a{i}">{inner}</g>"#)),
            // The same id once more, with little behind it.
            levels(&|i, inner| format!(r#"<g id="a{i}">{inner}</g><g id="a{i}"/>"#)),
            levels(&|i, inner| format!(r#"<g id="a{i}">{inner}</g>"#)).replace("#a", "#%61"),
            // Patterns filled with patterns, by attribute, style and sheet.
            format!(r##"<pattern id="p">{rects}</pattern><g fill="url(#p)">{rects}</g>"##),
            format!(
                r##"<pattern id="p">{rects}</pattern><g style="fill : url( '#p' )">{rects}</g>"##
            ),
            format!(
                r##"<style>.x, g .y{{fill:url(#p)}}</style><pattern id="p">{rects}</pattern><g class="a y">{rects}</g>"##
            ),
            // A heavy marker on every corner of a line.
            format!(
                r##"<marker id="m">{rects}</marker><path marker-mid="url(#m)" d="M0 0{}"/>"##,
                "L1 1".repeat(3000)
            ),
            r##"<g id="a" mask="url(#b)"/><mask id="b"><use href="#a"/></mask>"##.to_owned(),
            r##"<use href="#a" xlink:href="#b"/>"##.to_owned(),
            r##"<filter><feTurbulence numOctaves="9999999"/></filter>"##.to_owned(),
            r##"<filter><feGaussianBlur stdDeviation="1 1e9"/></filter>"##.to_owned(),
            r##"<rect filter="filter('http://evil.example/')"/>"##.to_owned(),
            // Pictures inside that are none, or too large.
            r##"<image href="data:image/png;base64,iVBORw0KGgo="/>"##.to_owned(),
            r##"<image href="data:image/png;base64,!"/>"##.to_owned(),
            r##"<style>a{font-family:"/*"} @font-face{x:y} b{font-family:"*/"}</style>"##
                .to_owned(),
        ];
        for body in &refused {
            assert!(
                probe(whole(body).as_bytes()).is_err(),
                "{}",
                &body[..body.len().min(200)]
            );
        }
        let wide = image::solid_png(300, 2, [1, 2, 3, 255]);
        let carried = whole(&format!(
            r#"<image href="data:image/png;base64,{}"/>"#,
            base64_of(&wide)
        ));
        assert!(check(carried.as_bytes(), 300, &Limits::default()).is_ok());
        assert!(check(carried.as_bytes(), 299, &Limits::default()).is_err());
        // A sheet's rule that uses a part is no circle by itself.
        let drawn = whole(
            r##"<style>.x{fill:url(#p)}</style><pattern id="p"><rect/></pattern><rect class="x"/>"##,
        );
        assert!(probe(drawn.as_bytes()).is_ok());
        const PLAIN: &str =
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><title>é</title></svg>"#;
        for start in [
            "\n<?xml version=\"1.0\"?>",
            "<?xml encoding=\"UTF-8\"?>",
            "<?xml version=\"1.0\" encoding=\"UTF-8?>",
            "<?xml version=\"1.0\" encoding=\"US-ASCII\"?>",
        ] {
            assert!(
                probe(format!("{start}{PLAIN}").as_bytes()).is_err(),
                "{start}"
            );
        }
    }

    const BARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">"#;

    #[test]
    fn a_rule_is_noted_once_for_each_of_its_keys() {
        // A rule that names one key over and over is about that key once:
        // counted for every time, it would be more than is noted.
        let refs: String = (0..2_000).map(|i| format!("x:url(#p{i});")).collect();
        let sheet = format!("{}a{{{refs}}}", "a,".repeat(2_000));
        let mut picture = Picture {
            room: sheet.len(),
            ..Picture::default()
        };
        picture.sheet(&sheet).unwrap();
        assert_eq!((picture.ruled, picture.rules["a"].len()), (2_000, 2_000));
        const { assert!(2_000 * 2_000 > MAX_REFS) };
    }

    #[test]
    fn rules_with_many_keys_and_references_have_an_end() {
        // No key alone has many references; all together have.
        let sheet = |keys: usize| {
            let keys: String = (1..keys).map(|k| format!("k{k},")).collect();
            let refs: String = (0..100).map(|i| format!("x:url(#p{i});")).collect();
            format!("{BARE}<style>{keys}a{{{refs}}}</style></svg>")
        };
        assert!(probe(sheet(MAX_REFS / 100).as_bytes()).is_ok());
        let told = probe(sheet(MAX_REFS / 100 + 1).as_bytes()).unwrap_err();
        assert_eq!(told, TOO_MANY);
    }

    #[test]
    fn names_that_are_not_closed_have_an_end() {
        // Each runs to the end of the value, one inside the other.
        let open = format!(r#"{BARE}<g filter="{}"/></svg>"#, "url(#".repeat(300));
        assert_eq!(probe(open.as_bytes()).unwrap_err(), TOO_MANY);
        // Closed, they are no more than is written.
        let closed = format!(r#"{BARE}<g filter="{}"/></svg>"#, "url(#a)".repeat(300));
        assert!(probe(closed.as_bytes()).is_ok());
    }

    #[test]
    fn a_property_is_named_once_for_all_its_references() {
        let mut picture = Picture {
            room: 1_000,
            ..Picture::default()
        };
        let list = "fill:url(#a) url(#b); x:url(#a);MARKER-end : url('#c');stroke url(#d)";
        let found = picture.refs_in(list, None).unwrap();
        let expected = [
            (0, Times::Below),
            (1, Times::Below),
            (0, Times::Once),
            (2, Times::Corners),
            (3, Times::Below),
        ];
        assert_eq!(found, expected);
        // An attribute is one property, whatever stands in it.
        let found = picture.refs_in("url(#a); x:url(#b)", Some("Stroke"));
        assert_eq!(found.unwrap(), [(0, Times::Below), (1, Times::Below)]);
    }

    fn base64_of(data: &[u8]) -> String {
        const SIGNS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            for i in 0..4 {
                out.push(if i <= c.len() {
                    char::from(SIGNS[(n >> (18 - 6 * i) & 63) as usize])
                } else {
                    '='
                });
            }
        }
        out
    }
}
