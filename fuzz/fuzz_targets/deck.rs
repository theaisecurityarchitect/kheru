//! JSON as a program or a model writes it.
#![no_main]

use kheru_fuzz::{pictures, render};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|json: &[u8]| {
    let assets = pictures();
    if let Some(out) = render(json, &assets) {
        // The same input gives the same file.
        if let Ok(again) = kheru::render(json, &assets, &kheru_fuzz::limits()) {
            assert!(again.pptx == out.pptx, "two files from one input differ");
        }
    }
});
