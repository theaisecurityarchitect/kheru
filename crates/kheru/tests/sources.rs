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

/// The libraries open no file, no connection and no process, read no
/// environment and start no thread: a program that builds them in can rely
/// on it. Only the command line (`main.rs` and the fonts it looks for) may.
#[test]
fn the_libraries_touch_nothing_outside() {
    const WORDS: [&str; 12] = [
        "std::fs",
        "std::net",
        "std::env",
        "std::thread",
        "std::process",
        "std::os",
        "File::open",
        "File::create",
        "TcpStream",
        "UdpSocket",
        "spawn(",
        "env!(\"HOME",
    ];
    const COMMAND_LINE: [&str; 2] = ["main.rs", "fontbook.rs"];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen = 0;
    for krate in ["kheru", "kheru-ooxml", "kheru-view"] {
        let mut dirs = vec![root.join(krate).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs")
                    || (krate == "kheru" && COMMAND_LINE.contains(&name.as_str()))
                {
                    continue;
                }
                seen += 1;
                let text = std::fs::read_to_string(&path).unwrap();
                for word in WORDS {
                    assert!(!text.contains(word), "{}: {word}", path.display());
                }
                // `use std::{fs, …}` names them without the words above.
                for (_, rest) in text
                    .match_indices("use std::{")
                    .map(|(i, _)| text.split_at(i))
                {
                    let group = &rest[..rest.find("};").unwrap_or(rest.len())];
                    let names = group.split(|c: char| !(c.is_alphanumeric() || c == '_'));
                    for name in names {
                        assert!(
                            !["fs", "net", "env", "thread", "process", "os"].contains(&name),
                            "{}: std::{name}",
                            path.display()
                        );
                    }
                }
            }
        }
    }
    assert!(seen > 100, "{seen}");
}
