//! Sounds, films and subtitles.
#![no_main]

use kheru_ooxml::{clip, subtitles::Subtitles};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = clip::sniff(bytes);
    let _ = clip::stays_here(bytes);
    if let Ok(read) = Subtitles::read(bytes) {
        let vtt = read.to_vtt();
        let again = Subtitles::read(vtt.as_bytes())
            .unwrap_or_else(|e| panic!("what was written is not read: {e}\n{vtt}"));
        assert_eq!(read.count(), again.count(), "{vtt}");
        assert!(again.to_vtt() == vtt, "subtitles change on their way");
    }
});
