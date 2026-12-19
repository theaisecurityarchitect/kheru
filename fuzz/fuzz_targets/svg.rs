//! Drawings in SVG. One that is let through loads and runs nothing.
#![no_main]

use std::time::Duration;

use kheru_fuzz::package_limits;
use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(|bytes: &[u8]| -> Corpus {
    let limits = package_limits();
    if kheru_ooxml::svg::check(bytes, 2_000, &limits).is_err() {
        return Corpus::Keep;
    }
    let root = kheru_ooxml::xml::parse(bytes, &limits).expect("what was checked is XML");
    root.walk(&mut |e| {
        let name = e.local().to_ascii_lowercase();
        assert!(
            !matches!(name.as_str(), "script" | "foreignobject" | "iframe"),
            "{name} in a checked SVG"
        );
        for a in &e.attrs {
            let name = a.name.to_ascii_lowercase();
            assert!(!name.starts_with("on"), "{name} in a checked SVG");
        }
    });
    let time = Duration::from_secs(5);
    let _ = kheru_view::svg_lacks(bytes, &limits, time);
    let _ = kheru_view::draw_svg(bytes, 200, 2_000, &limits, time);
    Corpus::Keep
});
