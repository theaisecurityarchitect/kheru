//! A presentation from elsewhere, one part of which is made up: what is done
//! with it as a digit, the name of the part, and in the next line what it
//! holds.
#![no_main]

use kheru_fuzz::{base, use_file};
use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(|input: &[u8]| -> Corpus {
    let Some(end) = input.iter().position(|b| *b == b'\n').filter(|n| *n > 0) else {
        return Corpus::Reject;
    };
    let mut pkg = base().clone();
    let Some(part) = std::str::from_utf8(&input[1..end])
        .ok()
        .and_then(|name| pkg.get_mut(name))
    else {
        return Corpus::Reject;
    };
    part.data = input[end + 1..].to_vec();
    let Ok(file) = pkg.write() else {
        return Corpus::Reject;
    };
    use_file(file, input[0]);
    Corpus::Keep
});
