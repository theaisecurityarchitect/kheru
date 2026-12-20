//! Metafiles of Windows, ink and fonts. What is made of the first two is an
//! SVG that is let through as any other.
#![no_main]

use std::time::Duration;

use kheru_fuzz::package_limits;
use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(|bytes: &[u8]| -> Corpus {
    let mut limits = package_limits();
    limits.max_xml_bytes = u64::MAX;
    let ink = kheru_view::ink_svg(bytes, &limits);
    let drawing = kheru_view::metafile_svg(bytes, std::time::Duration::from_secs(60)).map(|d| d.0);
    kheru_view::font_names(&mut std::io::Cursor::new(bytes));
    kheru_view::FontBook::new(vec![bytes.to_vec()]);
    for svg in [ink, drawing].into_iter().flatten() {
        if svg.len() > 1 << 20 {
            continue;
        }
        kheru_ooxml::xml::parse(svg.as_bytes(), &limits).expect("what is written is XML");
        let _ = kheru_view::draw_svg(svg.as_bytes(), 100, 100_000, &limits, Duration::from_secs(5));
    }
    Corpus::Keep
});
