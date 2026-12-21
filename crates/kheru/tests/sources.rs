//! Where the code Kheru is built from comes from: crates.io, or one of the
//! sister projects at a commit named in full. cargo-deny allows the places;
//! that each is pinned is looked at here.

const CRATES: &str = "registry+https://github.com/rust-lang/crates.io-index";
const SISTERS: [&str; 3] = [
    "git+https://github.com/theaisecurityarchitect/iteru.git?rev=",
    "git+https://github.com/theaisecurityarchitect/heseb.git?rev=",
    "git+https://github.com/theaisecurityarchitect/medu.git?rev=",
];

/// Whether a source is crates.io, or a sister project at one commit that is
/// named in full.
fn known(source: &str) -> bool {
    let fixed = |rest: &str| {
        rest.split_once('#').is_some_and(|(asked, got)| {
            asked == got && got.len() == 40 && got.bytes().all(|b| b.is_ascii_hexdigit())
        })
    };
    source == CRATES
        || SISTERS
            .iter()
            .any(|s| source.strip_prefix(s).is_some_and(fixed))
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
        for source in &sources {
            assert!(known(source), "{lock}: {source}");
        }
        for sister in SISTERS {
            assert!(
                sources.iter().any(|s| s.starts_with(sister)),
                "{lock}: {sister}"
            );
        }
    }
    let commit = "0123456789012345678901234567890123456789";
    assert!(known(&format!("{}{commit}#{commit}", SISTERS[1])));
    for wrong in [
        format!("{}main#{commit}", SISTERS[0]),
        format!("git+https://example.org/iteru?rev={commit}#{commit}"),
        format!("git+file:///Users/somebody/iteru?rev={commit}#{commit}"),
        "registry+https://example.org/index".into(),
    ] {
        assert!(!known(&wrong), "{wrong}");
    }
}
