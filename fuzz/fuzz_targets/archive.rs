//! An archive from elsewhere. One that can be read is written and read again.
#![no_main]

use kheru_fuzz::package_limits;
use kheru_ooxml::opc::Package;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let limits = package_limits();
    let Ok(pkg) = Package::read(bytes, &limits) else {
        return;
    };
    for name in pkg.names() {
        let _ = pkg.xml(name, &limits);
    }
    if let Ok(written) = pkg.write() {
        let again = Package::read(&written, &limits)
            .unwrap_or_else(|e| panic!("what was written is not read: {e}"));
        assert!(pkg.names().eq(again.names()), "parts got lost");
    }
    kheru_fuzz::draw(bytes);
});
