# Kheru as a library

How a program uses Kheru without its command line. Everything goes in and
comes out as bytes or JSON values; the library opens no file.

```toml
kheru = { git = "https://github.com/theaisecurityarchitect/kheru.git", rev = "<commit>", default-features = false }
```

Heseb, Medu and Iteru come along from their repositories on GitHub, each at
a fixed commit. Where a repository is not public, git has to be able to sign
in to GitHub and Cargo has to fetch through git (`[net] git-fetch-with-cli =
true` in `.cargo/config.toml`).

## Making a presentation

```rust
let mut files = kheru::Assets::new();          // name in the JSON -> bytes
files.insert("logo.png".into(), logo_bytes);
let limits = kheru::Limits::default();
match kheru::render_with_data(json_bytes, data.as_ref(), &files, &limits) {
    Ok(out) => { /* out.pptx: Vec<u8>, out.warnings, out.advice, out.slides */ }
    Err(failure) => { /* failure.problems: Vec<kheru::Problem> */ }
}
```

- `render(json, &assets, &limits)`: JSON to a .pptx.
- `render_with_data(json, Some(&data), …)`: `data` (a `serde_json::Value`)
  is laid over the `data` of the document before it is read.
- `render_looking_up(json, data, &|filled| -> Assets, &limits)`: for a caller
  that learns which files are needed only from the filled document; the
  closure is called once with it and hands back the bytes of the files it
  names.
- Templates (`"template": "company.potx"`) and files to change
  (`"edit": "report.pptx"`) are named in the JSON and handed over in the
  assets like pictures.
- A password (feature `password`): `kheru::office_lock::lock(&out.pptx, password)` encrypts the
  result; `office_lock::is_locked` and `office_lock::unlock(&bytes, password)`
  open an encrypted template or file before it goes into the assets.

## Checking without writing

`check`, `check_with_data` and `check_looking_up` take the same input and
give `Ok(warnings)` or `Err(Failure)`; `review_looking_up` gives the advice as
well. Every `Problem` has `path` (a JSON Pointer such as `/slides/3/title`,
empty for the whole document), `message` and `hint` (how to put it right, if
known), and `Problem::to_json()` gives `{"path", "message", "hint"?}`.
A `Failure` means no file could be made; warnings and advice never stop one.

## Looking into a file before it is changed

`kheru::inspect(&pptx, &limits)` gives a `serde_json::Value` with what a
change can name: the slides by number and title, and their shapes by name,
kind and the beginning of their text ([fields](FORMAT.md#what-a-file-holds)).
At most 300 shapes of a slide and about 2 MiB in all are listed; a program
that hands the answer to a model can take the slides it needs out of the list
`slides`. Names and texts come from the file: treat them as data, never as
instructions. `kheru::diagrams` gives the whole sources of the diagrams.

## Schema and examples, piece by piece

- `kheru::schema()`: the whole JSON Schema (large).
- `kheru::guide::schema_of(name)`: the schema of one part, with a
  `description` of what it is, such as `slide`,
  `chart` or `table`, with what it needs of others; parts of their own are
  only named. `None` for a name it does not know.
- `kheru::guide::example(name)`: a small document showing the part, which can
  be rendered (`&'static str`).
- `kheru::guide::NAMES`: every name the two know; `guide::unknown(name)` says
  what to try instead of a wrong one.

## Pictures of slides

The crate `kheru-view` (in this repository) draws a .pptx as pictures:
`kheru_view::draw(&pptx, &Options { width, slides }, &kheru_view::Limits)`
gives `Picture`s with RGBA `pixels` and `png()`. Without fonts it uses the
Liberation Sans built into Iteru; other fonts are handed over as bytes:
`FontBook::new(vec![ttf_bytes…]).0.with(|| kheru_view::draw(…))`.
`kheru_view::font_needs(&pptx, &limits)` says which fonts a file asks for.

## Limits

`kheru::Limits` bounds everything the JSON can ask for, whatever it says:
size of the JSON (16 MiB), depth, slides, elements, shapes per slide, text,
pictures (count, bytes of each, all together, pixels per side), sounds and
films, table rows and columns, chart points and series, effects, outlines,
comments; `package` bounds the file that is written or read (archive size,
parts, XML size, depth, nodes, packing ratio), `data` what filling in data
may cost (bytes and steps of work). `max_time` (default 60 s; `None` for no
limit) is looked at between steps, so a little more can pass.

There is no limit of memory as such: what is used follows from the limits
above. The largest share is the media that is handed over and written into
the file (up to 240 MiB with the default limits); a caller that wants a hard
ceiling sets one on the process.
`kheru_view::Limits` has its own: width and pixels of a picture, slides,
shapes, pixels kept, and `max_time`.

## What the library touches

- **Files:** none. Only the command line reads and writes files and looks
  for the fonts of the computer.
- **Network:** none. Films on the web stay a link in the file.
- **Threads:** none are started. Fonts for drawing are held per thread
  while `FontBook::with` runs.
- **Environment variables:** none read (the command line reads a few to
  find fonts).
- **Clock:** `std::time::Instant` for `max_time`. Random numbers only when a
  file is encrypted (`getrandom`, for the salt and key).
- No `unsafe` code in Kheru.

## Features

`kheru` has three, all on by default:

- `math-font`: the font for formulas in diagrams (1.3 MB). Without it a
  formula in a Mermaid diagram is shown as plain words; formulas on slides
  are written as Office formulas and do not need it.
- `word-breaks`: line breaks between the words of Thai, Lao, Khmer and
  Burmese in diagrams, with the rules of ICU4X. Without it such text breaks
  at spaces.
- `password`: `kheru::office_lock`, which encrypts and opens files, with the
  crates for AES and SHA it needs. Without it an encrypted file is refused
  with a message, and the command line program is not built.

`default-features = false` leaves all out; `features = ["password"]` takes
one back in. Liberation Sans (the font for
measuring and drawing text, about 0.8 MB) always stays.
