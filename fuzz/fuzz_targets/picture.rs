//! Pictures: PNG, JPEG, GIF and BMP.
#![no_main]

use kheru_fuzz::{limits, package_limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = kheru_ooxml::image::orientation(bytes);
    let _ = kheru_ooxml::image::lies_wrong(bytes);
    let Ok(info) = kheru_ooxml::image::sniff(bytes, 2_000, &package_limits()) else {
        return;
    };
    let (w, h) = info.size_pt();
    assert!(
        w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0,
        "{w} x {h}"
    );
    let _ = kheru_view::colors(bytes, &info, 4, 4);
    let _ = kheru_view::mean(bytes, &info);
    // The whole way, with what is turned and cleaned on it.
    let mut assets = kheru::Assets::new();
    assets.insert("p".into(), bytes.to_vec());
    let json = br#"{"kheru": 1, "slides": [{"title": "T", "background_picture": "p"}]}"#;
    let _ = kheru::render(json, &assets, &limits());
});
