//! A presentation from elsewhere that is well-formed and wrong: values,
//! references and elements are exchanged, doubled or missing. The first byte
//! says what is done with it, and every five bytes after it are one change.
#![no_main]

use kheru_fuzz::{base, package_limits, use_file};
use kheru_ooxml::xml::{Element, Node};
use libfuzzer_sys::{Corpus, fuzz_target};

/// Values that have harmed readers before.
const VALUES: &[&str] = &[
    "",
    "0",
    "1",
    "-1",
    "2",
    "255",
    "256",
    "65535",
    "2147483647",
    "-2147483648",
    "4294967295",
    "9223372036854775807",
    "-9223372036854775808",
    "18446744073709551616",
    "1e308",
    "-1e-308",
    "NaN",
    "inf",
    "0.5",
    "100000",
    "-100000",
    "914400",
    "51206400",
    "rId1",
    "rId2",
    "rId99",
    "true",
    "ctrTitle",
    "body",
    "none",
    "Ō\u{301}\u{202e}",
    "../../../x",
    "http://example.org/",
    "file:///etc/passwd",
    "ppt/slides/slide1.xml",
    "slide1.xml",
    "Sheet1!$A$1:$XFD$1048576",
    "Sheet1!$B$2:$B$3",
    "#REF!",
    "0%",
    "#,##0.00;[Red]-0",
    "{",
    "FFFFFF",
    "accent1",
    "phClr",
];

fn nth<'a>(el: &'a mut Element, n: &mut usize) -> Option<&'a mut Element> {
    if *n == 0 {
        return Some(el);
    }
    *n -= 1;
    el.elements_mut().find_map(|child| nth(child, n))
}

fn count(el: &Element) -> usize {
    1 + el.elements().map(count).sum::<usize>()
}

fn twist(root: &mut Element, which: usize, how: u8, value: u8) {
    let mut n = which % count(root);
    let Some(el) = nth(root, &mut n) else {
        return;
    };
    let other = VALUES[usize::from(value) % VALUES.len()];
    let at = usize::from(value);
    match how % 6 {
        // Most files are made of attributes.
        0 | 1 => {
            let many = el.attrs.len().max(1);
            if let Some(a) = el.attrs.get_mut(usize::from(how / 6) % many) {
                a.value = other.to_owned();
            }
        }
        2 => el.children = vec![Node::Text(other.to_owned())],
        3 if !el.children.is_empty() => {
            el.children.remove(at % el.children.len());
        }
        4 if !el.children.is_empty() => {
            let again = el.children[at % el.children.len()].clone();
            for _ in 0..1 + how / 64 {
                el.children.push(again.clone());
            }
        }
        // An element within itself.
        5 if count(el) < 200 => {
            let inner = el.clone();
            el.children.insert(0, Node::Element(inner));
        }
        _ if !el.attrs.is_empty() => {
            el.attrs.remove(at % el.attrs.len());
        }
        _ => {}
    }
}

fuzz_target!(|input: &[u8]| -> Corpus {
    let Some((way, changes)) = input.split_first() else {
        return Corpus::Reject;
    };
    let mut pkg = base().clone();
    let names: Vec<String> = pkg
        .names()
        .filter(|n| n.ends_with(".xml") || n.ends_with(".svg"))
        .map(str::to_owned)
        .collect();
    let limits = package_limits();
    for change in changes.chunks_exact(5).take(12) {
        let name = &names[usize::from(change[0]) % names.len()];
        let Ok(mut root) = pkg.xml(name, &limits) else {
            continue;
        };
        let which = usize::from(u16::from_le_bytes([change[1], change[2]]));
        twist(&mut root, which, change[3], change[4]);
        let xml = root.to_document();
        if let Some(part) = pkg.get_mut(name) {
            part.data = xml.into_bytes();
        }
    }
    let Ok(file) = pkg.write() else {
        return Corpus::Reject;
    };
    use_file(file, *way);
    Corpus::Keep
});
