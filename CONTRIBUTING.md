# Contributing

Kheru is meant to become a project of its community. Issues, ideas and pull
requests are welcome: a slide that looks wrong in PowerPoint, Keynote or
LibreOffice, a template that is not read as it should be, something a
presentation needs that the JSON cannot say, a message that does not help.
A vulnerability goes to the private report described in
[SECURITY.md](SECURITY.md), not to an issue. A new way in or out of Kheru
gets a line in the [threat model](docs/THREAT-MODEL.md). Please check your
change as below before you send it.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check
```

What reads foreign data has targets for a fuzzer that follows which code a
run reaches: `deck` (the JSON), `change` (changes to a presentation), `part`
(a presentation with one part made up), `twisted` (one that is well-formed
and wrong), `archive`, `svg`, `picture`,
`metafile` (EMF, WMF, ink) and `clip` (sounds, films, subtitles). They need
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and a nightly compiler:

```sh
cargo build
python3 -I fuzz/begin.py    # something to begin with, from the examples
cargo +nightly fuzz run part -- -max_total_time=600 -max_len=65536 -timeout=25 -rss_limit_mb=3000
sh fuzz/all.sh 60           # every target for 60 seconds
cargo deny --manifest-path fuzz/Cargo.toml check
```

`.github/workflows/fuzz.yml` does the same on its own once a week. What a run
finds gets a test in the crate it concerns. The code in `fuzz/`
stands apart from the workspace: libFuzzer, which is C++ under the licence
NCSA, is part of no library and no program of Kheru.

- Three sister projects come from their repositories on GitHub, each at a
  fixed commit: Heseb (Kheru encrypts with a part of it), Medu (fills in
  data) and Iteru (draws diagrams). `.cargo/config.toml` lets Cargo fetch
  them through git, which can sign in where a repository is not public. To
  move on to a newer commit, change `rev` in `Cargo.toml` and run
  `cargo build`, here and in `fuzz/`.
- No C or C++ dependencies. A new dependency needs a reason.
- Every feature has a test that looks at the result: the file is read
  back, and shown as a picture where that is possible.
- Every limit has a test that reaches it.
- A new way in or out gets a line in `docs/THREAT-MODEL.md`, with its test.
- Code adapted from another project keeps its licence notice and is listed in
  `NOTICE`.
- A new element gets an example in `crates/kheru/src/samples`.
- `evals/tasks.json` holds tasks for a model that writes presentations;
  `python3 -I evals/check.py prepare <directory>` makes a directory for each,
  `check <directory>` looks at the `result.pptx` left there, and `selftest`
  tries the checks with right and wrong answers.
- A roadmap item is ticked when it works, is tested and is documented.
