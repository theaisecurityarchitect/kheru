//! What the tests share.
#![allow(dead_code)]

use kheru_ooxml::opc::{Package, ROOT};
use kheru_ooxml::xml::Element;

/// Every relationship id an element or its children refer to.
fn rel_ids(el: &Element, out: &mut Vec<String>) {
    for name in ["id", "embed", "link"] {
        if let Some(v) = el.attr_ns(kheru_ooxml::ns::R, name)
            && !v.is_empty()
        {
            out.push(v.to_owned());
        }
    }
    for child in el.elements() {
        rel_ids(child, out);
    }
}

/// Reads a file back and checks that it holds together: every part is
/// well-formed, every relationship leads somewhere, and every reference in
/// the XML has its relationship.
pub fn sound(pptx: &[u8]) -> Package {
    let limits = kheru_ooxml::Limits::default();
    let pkg = Package::read(pptx, &limits).expect("the file is a package");
    let names: Vec<String> = pkg.names().map(str::to_owned).collect();
    for source in names.iter().map(String::as_str).chain([ROOT]) {
        if let Some(rels) = pkg.rels(source) {
            for rel in rels.iter().filter(|r| !r.external) {
                let target = pkg.target(source, &rel.id).expect("a target");
                assert!(
                    pkg.contains(&target),
                    "{source} points to {target}, which is missing"
                );
            }
        }
        if source.ends_with(".xml") {
            let root = pkg
                .xml(source, &limits)
                .unwrap_or_else(|e| panic!("{source}: {e}"));
            let mut ids = Vec::new();
            rel_ids(&root, &mut ids);
            for id in ids {
                let known = pkg.rels(source).is_some_and(|r| r.get(&id).is_some());
                assert!(
                    known,
                    "{source} uses the relationship {id}, which it does not have"
                );
            }
        }
    }
    pkg
}

/// The text of a part.
pub fn text(pkg: &Package, name: &str) -> String {
    String::from_utf8(
        pkg.get(name)
            .unwrap_or_else(|| panic!("no part {name}"))
            .data
            .clone(),
    )
    .expect("a part in UTF-8")
}
