//! Changes to a presentation that is there, and new ones that take it as a
//! template. It is called `report.pptx`.
#![no_main]

use std::sync::OnceLock;

use kheru_fuzz::{base, pictures, render};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|json: &[u8]| {
    static FILE: OnceLock<Vec<u8>> = OnceLock::new();
    let file = FILE.get_or_init(|| base().write().expect("the base is written"));
    let mut assets = pictures();
    assets.insert("report.pptx".into(), file.clone());
    render(json, &assets);
});
