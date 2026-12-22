# Kheru

Write PowerPoint presentations from JSON.

*Kheru* is Egyptian for voice. A person whose word was believed was called
*maa-kheru*, true of voice.

An AI agent, or any other program, describes a presentation as JSON: slides,
layouts, text, pictures, films, charts, notes. Kheru checks it, says exactly what is
wrong and what does not fit on a slide, and writes a PPTX file that people can
go on editing in PowerPoint.

- **Rust only.** A library and a small command line program. No browser, no
  JavaScript, no external program.
- **Few dependencies.**
- **Safe with hostile input.** Nothing in the input is executed. No network, no
  files beyond those handed over, and limits on size, counts and time
  ([details](SECURITY.md)).

Kheru is young. What works is ticked in the [roadmap](docs/ROADMAP.md).

## A first presentation

```json
{
  "kheru": 1,
  "theme": "midnight",
  "slides": [
    {"layout": "title", "title": "Heat pumps that pay for themselves", "subtitle": "Seed round"},
    {"title": "Planning a heat pump takes longer than building it", "bullets": [
      "Small factories burn gas for process heat",
      ["Planning a heat pump ", {"type": "strong", "text": "takes nine months"}]]},
    {"title": "31 plants run, and revenue follows", "numbers": [
      {"value": "31", "label": "plants running", "detail": "12 a year ago", "trend": "up", "state": "good"},
      {"value": "4.2 M€", "label": "revenue 2026"}]},
    {"title": "Revenue has more than doubled within the year", "source": "Source: monthly accounts", "chart": {
      "kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"],
      "series": [{"name": "2026", "values": [0.6, 0.9, 1.2, 1.5]}]}}
  ]
}
```

```sh
kheru render deck.json -o deck.pptx   # writes the file, prints warnings
kheru check deck.json                 # only says what is wrong or does not fit
kheru schema                          # the JSON Schema of the format, for programs
kheru schema chart                    # of one part, short enough to be read
kheru example chart                   # a small document that shows it; without a name: all parts
```

A slide says what it is for and what it holds; where things go follows from
that. The fields of a slide are shortcuts for the common cases (`bullets`,
`chart`, `table`, `numbers`, `timeline`, `team`, `quote`, `left` and `right`,
`takeaway`, `source`, `notes`, `comments`); `content` takes any mix of elements, and each element
can be placed by hand with `x`, `y`, `width` and `height`. The schema
describes every field.

Charts are real charts: their data travels in the file as a workbook, and
"Edit data" in PowerPoint opens it.

Problems name the place in the JSON, the reason, and where Kheru can tell,
the fix:

```
error: /slides/0/titel: "titel" is not a property of a slide (did you mean "title"?)
warning: /slides/3/content: the text "Our customers tell us that ..." needs 412 points of height but has 354
```

Errors stop the file from being written. Warnings do not: they point at text
that does not fit, elements that overlap or leave the slide, weak contrast,
small text and pictures without a description. Lines that begin with
`advice:` go further and say what would make the slides better; the reasons,
with sources, are in [What makes slides good](docs/GOOD_SLIDES.md).

Everything the format knows is described in [the format
reference](docs/FORMAT.md).

Larger examples are in [`examples`](examples): a pitch, a project status,
business figures, and a gallery of everything a slide can hold. Themes: `kheru`, `midnight`, `paper`, `slate`, `forest`
and `ember`; colours and fonts of each can be replaced.

## A company template

```json
{"kheru": 1, "template": "company.potx", "slides": [
  {"title": "Quarterly review", "subtitle": "December 2026"},
  {"title": "What changed", "bullets": ["Revenue grew by 12 %", "Costs stayed flat"]},
  {"title": "Our offices", "layout_name": "Picture with Caption", "picture": {"src": "office.jpg", "alt": "The Berlin office"}}
]}
```

`template` names a .pptx, .potx or .thmx file among the files handed over. Its
master, layouts, colours and fonts are kept as they are; its slides are
replaced by the new ones. Kheru picks the layout of the template that fits
each slide; `layout_name` picks one by the name PowerPoint shows. `theme`
and `size` have no effect with a template and are reported if given.

A template is not trusted. One that loads pictures or media from outside
itself, or that holds a control, an add-in or a part of an unknown kind, is
refused. Macros and links to files or programs are left out, and that is
reported. Nothing of its old slides stays, nor the names of the people who
commented on them. [SECURITY.md](SECURITY.md) has the details, and the
[threat model](docs/THREAT-MODEL.md) what is open.

## Changing a presentation that exists

```json
{"kheru": 1, "edit": "report.pptx", "changes": [
  {"replace": {"2025": "2026"}},
  {"slide": 1, "title": "Annual report", "subtitle": "For the board", "notes": "Greet the board."},
  {"slide": 3, "body": ["Revenue grew by 12 %", {"text": "mostly in Europe", "level": 1}]},
  {"slide": 4, "texts": {"Caption 4": "The new plant"}, "pictures": {"Picture 3": "plant.jpg"}},
  {"slide": 6, "remove": true},
  {"slide": 9, "move_after": 1},
  {"after": 2, "add": {"title": "What changed", "bullets": ["A new slide in the design of the file"]}}
]}
```

`kheru inspect report.pptx` lists the slides and the names of their shapes.
`edit` names a .pptx among the files handed over. Whatever the changes do
not name stays as it is: the other slides, the design, animations, charts.
A few things do not stay, because the file is not trusted or would be wrong
afterwards: macros, a signature, links to files or programs, the preview
picture and the list of slide titles in the properties. The result is a
plain presentation (.pptx), whatever the file was. Sections follow the
slides: a section starts where its first slide now stands.

- Slides are named by the number they have in the file as it was handed
  over, counted from 1. Removing, moving or adding a slide does not shift
  the numbers the other changes use.
- `replace` exchanges text wherever it stands on the slide, also in tables,
  and keeps its format. Without `slide` it is done on every slide. A text
  that is not found is reported. Speaker notes, the data of charts
  and the master are not searched.
- `title`, `subtitle` and `body` fill the placeholders of the slide; `texts`
  fills any shape by the name PowerPoint shows in its selection pane. The
  new text takes the format of the text that was there.
- `pictures` puts another picture into a picture shape. The shape keeps its
  place, size and frame; the picture is cut at the sides rather than
  distorted. Give `{"src": ..., "alt": ...}` to describe the new picture;
  the description of the old one does not stay.
- `notes` replaces the speaker notes, `hidden` hides or shows the slide,
  `transition` changes how it appears and `still` takes its effects off.
- `comments` adds comments to the slide; those it has stay.
- `add` takes a slide as in a new presentation and lays it out with the
  layouts, colours and fonts of the file. `after` says behind which slide
  it goes (0 for the start); without it, it goes to the end.

- `charts` and `tables` give a chart new numbers and a table new rows and
  columns; their look stays.
- `copy` makes another slide out of one of the file, also one for every
  entry of a list.

Macros in the file
are not carried over.

## Data

A presentation can be written once and filled many times. `data` holds the
values, `{{ ... }}` in any string takes one, `each` repeats slides, rows or
bullets over a list, `if` keeps or leaves out, `let` calculates:

```json
{"kheru": 1, "lang": "de",
 "data": {"regions": [{"name": "Nord", "revenue": 1840000}, {"name": "Süd", "revenue": 1210000}]},
 "let": {"total": "sum(regions.*.revenue)"},
 "slides": [
   {"title": "Umsatz", "subtitle": "{{ total | currency:EUR }}"},
   {"type": "each", "in": "regions", "as": "r", "content": [
     {"title": "{{r.name}}", "bullets": ["{{ r.revenue | currency:EUR }}"]}]}
 ]}
```

`kheru render deck.json --data figures.json -o deck.pptx` lays data from
another file over it; `kheru expand` prints the filled document. Numbers,
money and dates read as the language of the presentation writes them. A
file that is changed can hold placeholders in its own text; `{"fill":
true}` among the changes fills them. Data gives values, never parts of a
presentation, and filling is limited in size and work.
See [the format](docs/FORMAT.md#data) and `examples/regions.json`.

## Templates that come with Kheru

`templates/` holds five presentations to fill with your own data: a pitch,
a business report, a project status, a training course and a company
introduction. Each renders as it is, with example data; `--data` lays your
data over it, a part set to `null` is left out with its slide, and `lang`
and `labels` put it into another language:

```sh
kheru render templates/report.json --data q4.json -o report.pptx
```

[templates/README.md](templates/README.md) lists what each one takes.

## As a library

```rust
let json = std::fs::read("deck.json")?;
let mut assets = kheru::Assets::new();              // pictures, by the name the JSON uses
assets.insert("logo.png".into(), std::fs::read("logo.png")?);
let out = kheru::render(&json, &assets, &kheru::Limits::default())?;
std::fs::write("deck.pptx", out.pptx)?;
```

The library reads no files and opens no connections: what a presentation may
use is handed over in `assets`. The command line program reads pictures from
the folder of the JSON file, or from `--assets`, and never from outside it.
More, for a program that builds Kheru in: [Kheru as a library](docs/EMBEDDING.md).

## Drawings

Shapes, lines that stay attached to the shapes they join, outlines of your
own, and groups:

```json
{"layout": "title_only", "title": "How an order runs", "elements": [
  {"type": "shape", "shape": "rounded", "name": "Order", "content": "Order comes in",
   "x": 70, "y": 170, "width": 170, "height": 64},
  {"type": "shape", "shape": "diamond", "name": "Stock", "content": "In stock?",
   "x": 395, "y": 152, "width": 170, "height": 100},
  {"type": "line", "from": "Order", "to": "Stock", "end": "triangle"}
]}
```

A line that names elements follows them when they are moved in PowerPoint.
A `curve` takes a path as SVG writes it, or steps; a `polygon` corners or
a number of equal sides; a `group` holds elements together. See [the
format](docs/FORMAT.md#drawings) and `examples/drawings.json`.

## Diagrams

```json
{"title": "How an order runs",
 "diagram": "flowchart LR\n  A([Order]) --> B{In stock?}\n  B -- yes --> C[Pack]"}
```

Diagrams are written in the Mermaid notation, read and laid out by Iteru, the
sister project, and become shapes and attached lines in the colours of the
theme. See [the format](docs/FORMAT.md#diagrams) and `examples/diagrams.json`.

## Formulas and code

```json
{"title": ["When is ", {"type": "math", "tex": "p < 0.05"}, " enough?"],
 "equation": "\\bar{x} = \\frac{1}{n} \\sum_{i=1}^{n} x_i"}
```

Formulas in the notation of LaTeX become formulas that can be changed in
PowerPoint. Program code is coloured by its language. See
[Formulas](docs/FORMAT.md#formulas), [Code](docs/FORMAT.md#code) and
`examples/technical.json`.

## Icons

```json
{"title": "What customers get", "content": [{"type": "cards", "items": [
  {"icon": "shield", "title": "Secure", "text": "Keys stay in your own vault."},
  {"icon": "clock", "title": "Fast", "text": "Live in two weeks."}
]}]}
```

181 icons drawn for Kheru come along, for cards, figures, timelines and as
elements of their own. Each is a shape that PowerPoint can recolour. See
[the names](docs/FORMAT.md#icons) and `examples/icons.json`.

## Movement

```json
{"title": "Plan", "bullets": ["Hire", "Build", "Sell"],
 "build": "fade", "transition": {"kind": "push", "from": "bottom"}}
```

A slide appears with a `transition`; `build` lets its body come step by
step, and `animate` on an element lets it come, stand out, move along a
path or leave. Each effect is written the way PowerPoint writes it, so it
shows under its own name there and can be changed. See [the
format](docs/FORMAT.md#movement) and `examples/motion.json`.

A photo can fill a slide, with a veil that keeps the text on it readable, and
single slides can be dark among light ones. See [the
format](docs/FORMAT.md#pictures-behind-a-slide) and `examples/photos.json`.

A presentation can be encrypted with a password, see
[Passwords](docs/FORMAT.md#passwords).

## Looking at the result

```sh
kheru render deck.json -o deck.png --sheet 4   # all slides on one picture
kheru view deck.pptx -o slide.png --slides 3   # a slide of any presentation
```

Kheru draws the slides of a finished file itself, close to PowerPoint and
without any other program, so that whoever wrote the JSON can look at the
result. Text is set in the fonts of the computer; what is not drawn faithfully is said. See
[Slides as pictures](docs/FORMAT.md#slides-as-pictures).

The tools below are for checking Kheru itself.

`tools/preview.sh` renders every slide as a PNG with Quick Look, which is
quick but draws charts poorly. `tools/powerpoint.sh` lets PowerPoint for Mac
open a file and save it as PDF and PNGs: the test that counts.
`tools/sheet.js` puts those PNGs on one sheet, to see a whole deck at
once; `tools/resave.sh` lets PowerPoint save a file again, which shows
what it understood of things a PDF does not show, such as comments.
`tools/connection-points.sh` measures in PowerPoint where lines can be
attached to each preset shape; the table in the code comes from it.
`tools/text-rooms.sh` measures there how much room each shape leaves for
its text. `tools/effects.sh` asks PowerPoint which transitions and effects it sees
in a file.
