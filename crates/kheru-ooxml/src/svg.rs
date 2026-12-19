//! Checking SVG pictures before they go into a file.
//!
//! An SVG is a program's input, not just a drawing: it can load things,
//! link, run scripts and keep a reader busy for minutes. Only what draws is
//! let through, only with addresses that point into the picture itself. The
//! rules are those of Hieratic, so both take the same pictures.

use std::collections::BTreeMap;

use crate::error::{Error, Limits, Result};
use crate::xml::{self, Attr, Element};

/// The namespace of SVG.
const SVG_NS: &str = "http://www.w3.org/2000/svg";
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

fn is_note_namespace(uri: &str) -> bool {
    NOTE_NAMESPACES
        .iter()
        .any(|n| uri == *n || (n.ends_with('/') && uri.starts_with(n)))
}

/// Checks text that a program may read as CSS or as an address: nothing
/// in it may load or run anything. `sheet` says that it is a whole style
/// sheet and not one value, `note` that it is a note of a drawing program,
/// where paths of files are common.
fn value_is_safe(value: &str, sheet: bool, note: bool) -> std::result::Result<(), String> {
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
    if sheet && (text.contains('\\') || text.contains('@')) {
        return Err(
            "the style sheet of the SVG has a backslash or an \"@\" rule; such sheets can hide what they load and are refused"
                .into(),
        );
    }
    if !sheet && !note && text.contains('\\') {
        return Err(
            "an attribute of the SVG has a backslash; such values can hide what they load and are refused"
                .into(),
        );
    }
    Ok(())
}

/// Whether an address inside an SVG is a small bitmap carried along.
fn is_bitmap_address(value: &str) -> bool {
    let lower = value
        .trim_start_matches(|c: char| c.is_ascii_whitespace())
        .to_ascii_lowercase();
    [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/gif;base64,",
    ]
    .iter()
    .any(|p| lower.starts_with(p))
}

/// Checks an SVG and tells its width and height in CSS pixels.
///
/// Refuses what could reach outside the file or run, and what would take a
/// reader very long to draw.
pub fn check(data: &[u8], limits: &Limits) -> Result<(f64, f64)> {
    look(data, limits).map_err(|e| match e {
        Refused::Said(why) => Error::Invalid(why),
        Refused::Xml(e) => e,
    })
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

fn look(data: &[u8], limits: &Limits) -> std::result::Result<(f64, f64), Refused> {
    if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) || data.contains(&0) {
        return Err("the SVG must be stored as UTF-8".into());
    }
    // Instructions to the program that reads the file can name style
    // sheets, and the reader below passes them over: look for them here.
    let body = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let start = body
        .iter()
        .position(|c| !c.is_ascii_whitespace())
        .unwrap_or(0);
    let mut after = &body[start..];
    if after.starts_with(b"<?xml") && after.get(5).is_some_and(u8::is_ascii_whitespace) {
        let end = after
            .windows(2)
            .position(|w| w == b"?>")
            .ok_or("the SVG cannot be read: its first line does not end")?;
        let declaration = String::from_utf8_lossy(&after[..end]).to_ascii_lowercase();
        if let Some(at) = declaration.find("encoding") {
            // The name stands between quotes after the "=".
            let rest = declaration[at + 8..].trim_start();
            let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
            let named = match rest.chars().next() {
                Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next().unwrap_or_default(),
                _ => "",
            };
            if !matches!(named.trim(), "utf-8" | "utf8" | "us-ascii" | "ascii") {
                return Err("the SVG must be stored as UTF-8".into());
            }
        }
        after = &after[end + 2..];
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

    // Walk every element without recursion. What each one stands for
    // when it is drawn is counted on the way: its place in `drawn`, that
    // of the element around it, and the name it refers to.
    let mut drawn: Vec<(usize, Option<&str>)> = Vec::new();
    let mut named: BTreeMap<&str, usize> = BTreeMap::new();
    let mut stack = vec![(&root, usize::MAX)];
    while let Some((e, around)) = stack.pop() {
        let own = drawn.len();
        drawn.push((around, None));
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
            attribute_is_safe(a, name, drawing)?;
        }
        if drawing && name == "style" {
            value_is_safe(&e.text(), true, false)?;
        }
        if drawing {
            if let Some(id) = e.attr("id") {
                named.entry(id).or_insert(own);
            }
            if name == "use" {
                drawn[own].1 = e
                    .attrs
                    .iter()
                    .find(|a| a.name == "href" || a.name.ends_with(":href"))
                    .map(|a| a.value.trim().trim_start_matches('#'));
            }
        }
        stack.extend(e.elements().map(|child| (child, own)));
    }
    is_soon_drawn(&drawn, &named)?;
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
    if name == "filter" {
        // A filter is worked out for every dot of its area.
        for key in ["width", "height", "filterRes"] {
            let large = e.attr(key).is_some_and(|v| {
                let number: String = v
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
                    .collect();
                number
                    .parse::<f64>()
                    .is_ok_and(|n| !(-10_000.0..=10_000.0).contains(&n))
            });
            if large {
                return Err("a filter of the SVG covers an area that is too large".into());
            }
        }
    }
    Ok(())
}

fn attribute_is_safe(a: &Attr, element: &str, drawing: bool) -> std::result::Result<(), String> {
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
    if drawing && !note && lower.starts_with("on") && lower.len() > 2 {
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
        if carries && is_bitmap_address(&a.value) {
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

fn is_soon_drawn(
    drawn: &[(usize, Option<&str>)],
    named: &BTreeMap<&str, usize>,
) -> std::result::Result<(), String> {
    // A few elements that use each other can stand for more shapes than
    // any program can draw. Count what the picture comes to: every
    // element counts itself, what is inside it, and what it uses. Children
    // come after their parents in `drawn`, so one pass from the end sums
    // up a tree; uses of what comes later need further passes.
    const MAX_DRAWN: u64 = 5_000_000;
    let mut weight: Vec<u64> = vec![1; drawn.len()];
    let mut settled = false;
    for _ in 0..48 {
        let mut next: Vec<u64> = vec![1; drawn.len()];
        for i in (0..drawn.len()).rev() {
            if let Some(target) = drawn[i].1.and_then(|name| named.get(name)) {
                next[i] = next[i].saturating_add(weight[*target]);
            }
            let (around, _) = drawn[i];
            if around != usize::MAX {
                next[around] = next[around].saturating_add(next[i]);
            }
        }
        if next.iter().any(|w| *w > MAX_DRAWN) {
            return Err(
                "the SVG uses its own parts over and over and comes to more shapes than can be drawn"
                    .into(),
            );
        }
        if next == weight {
            settled = true;
            break;
        }
        weight = next;
    }
    if !settled {
        return Err("the parts of the SVG use each other in a circle, or too deeply".into());
    }
    Ok(())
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
        check(data, &Limits::default()).map_err(|e| e.to_string())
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
            r##"<image href="data:image/png;base64,iVBORw0KGgo="/>"##,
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
}
