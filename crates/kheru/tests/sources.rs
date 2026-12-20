//! Where the code Kheru is built from comes from. cargo-deny cannot allow a
//! place on this computer by name, so that is looked at here.

const CRATES: &str = "registry+https://github.com/rust-lang/crates.io-index";
const ITERU: &str = "git+file://~/Projekte/iteru?rev=";

/// Whether a source is crates.io, or Iteru at one commit that is named in
/// full.
fn known(source: &str) -> bool {
    let fixed = |rest: &str| {
        rest.split_once('#').is_some_and(|(asked, got)| {
            asked == got && got.len() == 40 && got.bytes().all(|b| b.is_ascii_hexdigit())
        })
    };
    source == CRATES || source.strip_prefix(ITERU).is_some_and(fixed)
}

#[test]
fn only_known_sources() {
    for lock in ["../../Cargo.lock", "../../fuzz/Cargo.lock"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(lock);
        let text = std::fs::read_to_string(path).unwrap();
        let sources: Vec<&str> = text
            .lines()
            .filter_map(|l| l.strip_prefix("source = \"")?.strip_suffix('"'))
            .collect();
        assert!(sources.len() > 20);
        for source in sources {
            assert!(known(source), "{lock}: {source}");
        }
    }
    let commit = "0123456789012345678901234567890123456789";
    assert!(known(&format!("{ITERU}{commit}#{commit}")));
    for wrong in [
        format!("{ITERU}main#{commit}"),
        format!("git+https://example.org/iteru?rev={commit}#{commit}"),
        "registry+https://example.org/index".into(),
    ] {
        assert!(!known(&wrong), "{wrong}");
    }
}
