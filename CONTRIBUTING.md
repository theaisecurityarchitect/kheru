# Contributing

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check
```

- The sister projects Iteru, Heseb and Medu have to lie beside this folder
  (`../iteru`, `../heseb`, `../medu`): Kheru draws diagrams with the first,
  encrypts with a part of the second, and fills in data with a part of the
  third.
- No C or C++ dependencies. A new dependency needs a reason.
- Every feature has a test that looks at the result: the file is read
  back, and shown as a picture where that is possible.
- Every limit has a test that reaches it.
- A new way in or out gets a line in `docs/THREAT-MODEL.md`, with its test.
- Code adapted from another project keeps its licence notice and is listed in
  `NOTICE`.
- A roadmap item is ticked when it works, is tested and is documented.
