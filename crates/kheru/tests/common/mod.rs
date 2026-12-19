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
    holds(pptx).unwrap_or_else(|e| panic!("{e}"))
}

/// The same, saying what is wrong.
pub fn holds(pptx: &[u8]) -> Result<Package, String> {
    let limits = kheru_ooxml::Limits::default();
    let pkg = Package::read(pptx, &limits).map_err(|e| format!("not a package: {e}"))?;
    let names: Vec<String> = pkg.names().map(str::to_owned).collect();
    for source in names.iter().map(String::as_str).chain([ROOT]) {
        if let Some(rels) = pkg.rels(source) {
            for rel in rels.iter().filter(|r| !r.external) {
                if !pkg
                    .target(source, &rel.id)
                    .is_some_and(|t| pkg.contains(&t))
                {
                    return Err(format!(
                        "{source} points to {}, which is missing",
                        rel.target
                    ));
                }
            }
        }
        if source.ends_with(".xml") {
            let root = pkg
                .xml(source, &limits)
                .map_err(|e| format!("{source}: {e}"))?;
            let mut ids = Vec::new();
            rel_ids(&root, &mut ids);
            for id in ids {
                if !pkg.rels(source).is_some_and(|r| r.get(&id).is_some()) {
                    return Err(format!(
                        "{source} uses the relationship {id}, which it does not have"
                    ));
                }
            }
        }
    }
    Ok(pkg)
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
