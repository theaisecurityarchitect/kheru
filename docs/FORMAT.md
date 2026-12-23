# The format

A presentation is one JSON object. This page says what it may hold; the
JSON Schema (`kheru schema`) says the same for machines, field by field.
That of all parts together is long. `kheru schema slide` prints that of one
part (where a schema or a message sends you to "the part `chart`", it is
`kheru schema chart`), `kheru example slide` a small document that shows it, and
`kheru example` the names of all parts.

Words that mean the same as in Medu, the sibling project for typeset
documents, are spelled the same: `type`, `text`, `content`, `items`, `size`,
`weight`, `italic`, `color`, `fill`, `stroke`, `align`, `list`, `enum`,
`strong`, `emph`, `link` with `to`.

## The presentation

```json
{
  "kheru": 1,
  "lang": "en-GB",
  "theme": "kheru",
  "size": "16:9",
  "info": {"title": "Status December", "author": ["Project office"], "date": "2026-12-18"},
  "footer": {"text": "Project Atlas", "date": "December 2026", "number": true},
  "fit": "shrink",
  "slides": []
}
```

| Field | Meaning |
|---|---|
| `kheru` | The version of the format: 1. Required. |
| `slides` | The slides. Required, unless a file is changed with `edit`. |
| `lang` | The language of the text, such as `en-US` or `de-DE`. PowerPoint checks the spelling by it. |
| `theme` | A built-in theme: `kheru`, `midnight`, `paper`, `slate`, `forest`, `ember`; or an object with `base`, `colors`, `fonts` and `effects` to change one. |
| `size` | `16:9` (the default, 960 by 540 points), `4:3`, `16:10`, `a4`, `letter`, or an object with `width` and `height`. |
| `info` | `title`, `subject`, `author`, `keywords`, `date`: stored in the file. Without `date` no date is stored, so that the same input gives the same file. With `edit`, `title`, `subject` and `keywords` change these properties of the file, and an empty text takes one out; its author and its date stay. |
| `footer` | `text`, `date` (shown as given) and `number` (slide numbers) at the bottom of the slides. |
| `fit` | What happens to text that does not fit its box: `shrink` makes it smaller down to a readable size, `report` leaves it and warns, `grow` lets the box grow. |
| `transition` | How every slide appears that does not say it for itself, see [Movement](#movement). |
| `icons` | Icons of your own by name, see [Icons](#icons). |
| `template` | A .pptx, .potx or .thmx whose design is used, see [Templates](#templates). |
| `variant` | The number of the variant, where the template is a design (.thmx). |
| `master` | Which slide master of the template slides use that name none. |
| `edit`, `changes` | A .pptx that is changed, see [Changing a file](#changing-a-file). |

Some spellings that are met often are taken for the word that is meant, such
as `type` for `kind` in a chart, `heading` for `title`, `chartType` or
`donut`, where such a name can mean only one property and that is not there as
well. A warning says so once; the words of this page are the ones
to write. Where a spelling could be a slip, such as `titel`, nothing is
guessed: the error names what is close.

A theme changed in places:

```json
"theme": {"base": "paper",
          "colors": {"accent1": "#0b6e4f", "background2": "#f3efe6"},
          "fonts": {"heading": "Georgia", "body": "Calibri"}}
```

The colours of a theme are `background`, `text`, `background2`, `text2`,
`accent1` to `accent6` and `link`. Fonts are named, not shipped: the file
asks for the font, and the computer that shows it has to have it.
`effects` holds the `shadow` that `"shadow": true` gives an element, see
[Shadows, glows, reflections and soft edges](#shadows-glows-reflections-and-soft-edges), and `cards`:
whether the cards of numbers cast it.

## Slides

A slide says what it is for and what it holds. Where things go follows from
that. What makes slides good rather than only correct is in
[What makes slides good](GOOD_SLIDES.md).

```json
{"title": "The design is done and the build is on track", "bullets": ["All 42 requirements are agreed", "Testing begins in May"],
 "takeaway": "We keep the date.", "notes": "Mention the test run."}
```

| Field | Meaning |
|---|---|
| `layout` | What the slide is for: `title`, `section`, `text`, `two_columns`, `picture`, `comparison`, `quote`, `numbers`, `timeline`, `table`, `chart`, `team`, `statement` (one sentence, large), `closing`, `title_only`, `blank`. Left out, it follows from the content. |
| `title`, `subtitle` | The title; the second line of a title, section or closing slide. |
| `content` | The body: text and elements, one below the other. |
| `bullets` | A shortcut for a bulleted list as the body. |
| `left`, `right` | The columns of a `two_columns` or `comparison` slide; `left_title`, `right_title` are the headings of a comparison. |
| `picture`, `chart`, `table`, `quote`, `diagram`, `code`, `equation` | The one thing the slide shows. |
| `numbers`, `timeline`, `team` | The items of such a slide. |
| `takeaway` | One line under the content that sums the slide up. |
| `source` | Where the figures come from: a small line at the foot of the content. |
| `elements` | Elements placed by hand, on top of what the layout holds. |
| `notes` | Speaker notes. |
| `comments` | Comments for the people who work on the presentation. See [Comments](#comments). |
| `background`, `background_picture` | A fill, or a picture behind everything. See [Pictures behind a slide](#pictures-behind-a-slide). |
| `tone` | `dark` or `light` turns the colours of this slide around. |
| `section` | Starts a section of this name at this slide. |
| `hidden` | The slide is skipped when presenting. |
| `footer` | `false` leaves footer and slide number off this slide; `true` shows them on a slide with a picture behind it, where they are left out otherwise. |
| `transition` | How the slide appears: `fade`, `push`, `wipe`, … or an object. See [Movement](#movement). |
| `build` | An effect such as `fade` that builds the body up step by step. See [Movement](#movement). |
| `layout_name` | With a template: the layout to use, by the name PowerPoint shows. |
| `master` | With a template that has several slide masters: the one to use, by name or number, see [Templates](#templates). |

Without `layout`, a slide with a `chart` is a chart slide, one with `left`
or `right` has two columns, and so on; the first slide with nothing but a
title is the title slide. A `picture` on a slide with the layout `title`
fills the coloured panel at its side.

Figures, cards, timelines, people, tables, diagrams and status lines become
larger while there is room on the slide, up to one and a half times. One or two
figures are shown very large. The cards of figures with long labels are taller;
where the slide has no room for that, the words of all cards become smaller,
and a warning says when even that is not enough.

## Pictures behind a slide

```json
{"layout": "statement", "title": "Nine of ten guests come for the silence",
 "background_picture": "ridge.jpg", "tone": "dark"}
```

The picture fills the slide and is cropped where its proportions differ.
Between it and the text Kheru lays a veil in the colour of the background,
strong where the text stands and thin where the picture has the slide to
itself. If the content takes the whole width, the veil is even. How strong
it is can be chosen; 0 leaves it out:

```json
"background_picture": {"src": "ridge.jpg", "shade": 0.6}
```

The veil has the colour of the slide, or the one given as `background`. The
contrast of the text with what is really behind it, picture and veil, is
checked as on any other slide, at the darkest and the lightest places. A
picture that Kheru cannot look into, such as one of more than 40 million
points, counts as black and white everywhere. The logo and other
decoration of a template do not show on such a slide, as they would lie under
the veil; with `"shade": 0` they stay. Footer and slide number do not show on
such a slide unless it says `"footer": true`, and a title slide goes without
its coloured panel.

`tone` makes a slide dark in a light presentation, or light in a dark one.
Text and background, cards and lines change places with each other, the way
PowerPoint does it: the colours stay colours of the theme. If the first accent
colour is hard to see on the new background, another one of the theme takes
its place. Without a `tone`, a `background` on which the usual text cannot be
read but the other can turns the slide as well. Photographs mostly look better
behind a dark slide. In a light theme, `section` and `closing` slides have the accent
colour and stay as they are. In a dark theme they are dark like the others,
unless their `tone` or `background` says otherwise; the accent colour is then
a bar at the side, and a line under the title of a section.

Where a `tone`, a `background` or a `background_picture` would still leave
words of the layout unreadable, they get the colour of text or background if
that helps, word by word: titles and lists, also those whose colour a template
has fixed or filled with a picture. A colour you give yourself stays, with a
warning if it is hard to read.

A photo straight from a telephone is often stored on its side, with a note
how to turn it. PowerPoint does not heed that note, so Kheru turns such a
JPEG, here and wherever else a picture stands, and writes it again as finely
as it was. A photo of more than 64 million points, or one that cannot be read, stays as it
is with a warning.

`examples/photos.json` shows all of this.

## Comments

```json
{"title": "Plan for 2027", "bullets": ["Hire ten people"],
 "comments": [
   "Is ten enough?",
   {"comment": "The north needs a second office.", "author": "Grace Hopper",
    "date": "2026-12-17T09:30:00Z", "x": "50%", "y": "40%",
    "replies": [{"comment": "Agreed.", "author": "Ada Lovelace"}]}
 ]}
```

Comments are for the people who work on a presentation; they are not shown
when presenting. A comment is a text, or an object:

| Field | Meaning |
|---|---|
| `comment` | What is said: plain text; a line end starts a new line. Up to 5000 bytes. |
| `author` | Who says it, 1 to 255 characters on one line, without marks that turn the direction of writing. By default the first `author` of `info`, and "Author" if there is none. People are told apart by their name. |
| `initials` | 1 to 9 characters. By default the first letters of the name. A person the file knows already keeps the initials it has for them. |
| `date` | `"2026-01-31"` or `"2026-01-31T12:00:00Z"`, from the year 1900 on; the time is universal time. By default the `date` of `info`. A comment without any date gets the moment PowerPoint opens the file. |
| `x`, `y` | Where the mark of the comment sits on the slide, as for [placing elements](#placing-elements). By default the marks stand one under the other at the top left, below those that stand there already. |
| `replies` | Answers in order, each with `comment`, `author`, `initials`, `date`. Up to 100. |
| `settled` | `true` marks the matter as settled ("Resolved" in PowerPoint). |

A presentation has up to 2000 comments and answers. They are written in
the form every PowerPoint since 2007 reads; a current PowerPoint shows
them in its comments pane, with their answers. Only the form PowerPoint
writes since 2021 can say that a matter is settled: if one comment is, all
are written in it. Then every comment and answer needs a date, its own or
that of `info`, and older programs do not show them.

## Text

Text is a string, or a list of pieces:

```json
["Planning takes ", {"type": "strong", "text": "nine months"}, ", see ",
 {"type": "link", "to": "https://example.com", "text": "the study"}, "."]
```

| Piece | Meaning |
|---|---|
| `strong`, `emph`, `underline`, `strike` | Bold, italic, underlined, struck through. |
| `sub`, `super` | Lowered and raised. |
| `highlight` | A coloured background. |
| `code` | A font with letters of one width. |
| `span` | Text with settings of its own, see below. |
| `link` | `to` is an https, http, mailto or tel address, or a slide: `#3`, `#next`, `#previous`, `#first`, `#last`. `tooltip` is shown while the pointer rests on it. |
| `ref` | `to` is the `label` of a [formula](#formulas): shows "Equation 2" and leads to its slide. |
| `math` | A formula: `tex`, `alt`, see [Formulas](#formulas). |
| `linebreak` | A new line in the same paragraph. |
| `icon` | A small drawing as high as the letters: `icon`, `color`, `alt`, see [Icons](#icons). |
| `slide_number` | The number of the slide. |

Every piece, paragraph, list, text box and table cell takes these settings:
`font` (`heading` and `body` name the fonts of the theme), `size`, `weight`
(600 and above is bold), `italic`, `underline`, `strike`, `color`,
`highlight`, `smallcaps`, `case` (`upper`), `tracking` (space between
letters), `leading` (line spacing as a factor), `align` (`left`, `center`,
`right`, `justify`), `dir` (`ltr`, `rtl`) and `lang`.

## Content

`content`, `left`, `right`, `notes`, the cells of a table and the inside of
a shape all take content: a string, one element, or a list. In a list, each
entry is one block; a string is a paragraph, and a list inside the list is
one paragraph made of pieces. Markdown is not read: `**bold**` shows its
stars on the slide, and a warning says where and what to write instead.

```json
"content": [
  "A paragraph.",
  ["A paragraph with ", {"type": "emph", "text": "pieces"}, "."],
  {"type": "heading", "text": "A heading"},
  {"type": "list", "items": ["One", "Two", {"type": "list", "items": ["Two a", "Two b"]}]},
  {"type": "enum", "numbering": "a)", "start": 3, "items": ["Third", "Fourth"]}
]
```

| Element | What it is |
|---|---|
| `paragraph` | Text with its own settings: `text`. |
| `heading` | A heading inside the body: `text`, `level`. |
| `list` | A bulleted list: `items`, `marker` (one character, or the name of an [icon](#icons)). An item may hold further lists, up to nine levels. |
| `enum` | A numbered list: `items`, `numbering` (`1.`, `1)`, `a.`, `a)`, `A.`, `i.`, `I.`), `start`. |
| `text` | A box of text: `content`, `fill`, `stroke`, `radius`, `inset`, `shadow`, `valign`, `columns` (text flows through up to four), `fit`. |
| `picture` | See [Pictures](#pictures). |
| `video`, `audio` | A film or a sound, see [Sound and video](#sound-and-video). |
| `table` | See [Tables](#tables). |
| `diagram` | A diagram in the Mermaid notation, drawn with shapes: `source`, `alt`, see [Diagrams](#diagrams). |
| `code` | Program code in the colours of its language, see [Code](#code). Among other text it stands in the line. |
| `equation` | A formula on a line of its own: `tex`, `alt`, see [Formulas](#formulas). |
| `chart` | See [Charts](#charts). |
| `shape` | A shape, optionally with text: `shape`, `content`, `fill`, `stroke`, `radius`, `adjust`, `shadow`, `alt`. Shapes: `rect`, `rounded`, `ellipse`, `triangle`, `diamond`, `arrow_right`, `arrow_left`, `arrow_up`, `arrow_down`, `chevron`, `pentagon`, `tag` (a pentagon that points to the right), `star`, `hexagon`, `cloud`, `callout`, `heart`, `plus`, `pill`, or a preset name of DrawingML such as `flowChartDecision`. See [Drawings](#drawings) for `adjust`. |
| `line` | A line or arrow: `from` and `to`, each a point `[x, y]` or the name of an element; `route`, `stroke`, `start` and `end` (`arrow`, `triangle`, `circle`, `diamond`), `alt`. See [Drawings](#drawings). |
| `curve` | An outline of your own: `path`, `view`, and what a shape has. See [Drawings](#drawings). |
| `polygon` | A closed outline with straight sides: `points` or `sides`, and what a shape has. See [Drawings](#drawings). |
| `icon` | A small drawing: `icon` (its name), `color`, `background`, `thickness`, `align`, `alt`. See [Icons](#icons). |
| `group` | Elements that PowerPoint moves and sizes as one: `elements`, `name`, `alt`. See [Drawings](#drawings). |
| `numbers` | Key figures, up to six: `items` with `value`, `label`, `detail`, `trend` (`up`, `down`, `flat`), `state`, `color`, `icon`; `cards`. |
| `timeline` | Steps along a line, up to eight: `items` with `when`, `title`, `text`, `state`, `icon`. |
| `status` | One line per topic with a coloured badge, up to ten: `items` with `label`, `state`, `text`, `badge`, `icon`. |
| `cards` | Boxes side by side, up to twelve: `items` with `kicker`, `title`, `text`, `picture`, `icon`, `color` (of the icon and the kicker); `columns`. |
| `team` | People, up to twelve: `items` with `name`, `role`, `text`, `picture` or `icon`; `columns`. |
| `quote` | A quotation: `text`, `by`, `role`. |
| `columns` | Content side by side: `columns` (up to six, each takes content), `widths`, `gap`. |

States are `good`, `warning`, `bad`, `done`, `active`, `planned` and
`neutral`; each has its colour.

## Placing elements

Left alone, the elements of a body stand one below the other and share the
room. An element is placed by hand with a place on the grid or with exact
values; elements under `elements` are always placed by hand.

```json
{"type": "picture", "src": "plant.jpg", "alt": "The plant", "area": [7, 1, 6, 6]},
{"type": "text", "content": "Confidential", "x": "75%", "y": 20, "width": 200, "height": 30, "rotate": 5}
```

- `area` is `[column, row, columns, rows]` on a grid of 12 columns and 6
  rows that covers the content area of the slide, below the title. `[1, 1,
  6, 6]` is the left half, `[7, 1, 6, 3]` the upper right quarter.
- `x` and `y` are the left and top edge, measured from the left and top of
  the slide; `width` and `height` the size. A number is points (a 16:9
  slide has 960 by 540), a string may carry a unit (`2cm`, `10mm`, `1in`,
  `16px`, `12pt`) or be a share of the slide (`50%`).
- `width` and `height` work without a place as well: the element stays in
  its column and takes that size. What is looked at, such as a picture or a
  chart, then stands in the middle of the column, what is read, such as a
  text or a table, at its left. If there is less room, it gets what there
  is, with a warning. Beside `area` they are not used. A table that is given
  more height than it needs has higher rows.
- `rotate` turns the element clockwise, in degrees, a picture together
  with its caption. Tables, charts and elements of several parts (`cards`,
  `numbers` and the like) stay upright, with a warning.
- `flip` mirrors a shape, a curve, a polygon, an icon, a picture, a film or
  a group: `horizontal` swaps left and right, `vertical` top and bottom,
  `both` does both. Texts stay readable. With `rotate` the element is
  mirrored first and then turned.
- `name` is the name PowerPoint shows in its selection pane. It is written
  as given, so that the shape can be found by it when the file is changed
  later.
- `animate` is what the element does when the slide is presented, see
  [Movement](#movement).

What stands later in the JSON lies on top. Elements that reach beyond the
slide or lie on top of each other are reported as warnings.

A property that has no effect where it stands, such as `radius` on an
ellipse, `hole` in a pie or `state` of a figure without `detail`, is
reported as a warning too, with its path.

## Drawings

```json
{"layout": "title_only", "title": "How an order runs", "elements": [
  {"type": "shape", "shape": "rounded", "name": "Order", "content": "Order comes in",
   "x": 70, "y": 170, "width": 170, "height": 64},
  {"type": "shape", "shape": "diamond", "name": "Stock", "content": "In stock?",
   "x": 395, "y": 152, "width": 170, "height": 100},
  {"type": "line", "from": "Order", "to": "Stock", "end": "triangle"},
  {"type": "curve", "view": [24, 24], "x": 700, "y": 170, "width": 96, "fill": "accent2",
   "alt": "A star", "path": "M12 2l3.1 6.3L22 9.3l-5 4.9 1.2 6.9L12 17.8l-6.2 3.2L7 14.1 2 9.3l6.9-1z"}
]}
```

**Lines that hold on.** An end of a line is a point `[x, y]`, or the
`name` of an element of the same slide. A line that names an element is
attached to it: when the element is moved in PowerPoint, the line follows.
It may stand before the element in the JSON, and reach into a group.

- The line ends in the middle of a side; at a curve or polygon where the
  outline is met on the way out from the middle. Left alone it takes the
  side that faces its other end; `{"shape": "Order", "side": "bottom"}`
  names the side (`top`, `right`, `bottom`, `left`). The sides of an
  element turn with it.
- `route` is `straight`, `elbow` (with right angles) or `curved`. A line
  leaves a left or right side level and a top or bottom side upright, so
  sides that face each other give the calmest way. Between two sides that
  look the same way, such as top to top, it goes out and comes back. One
  that would have to run through an element it joins is drawn so, with a
  warning. A line from an element to itself is an error.
- Lines hold on to text boxes, pictures, curves, polygons and shapes. Where
  these points lie differs: a rectangle, a diamond or an ellipse has them
  in the middle of its sides, an arrow at its tip, its tail and the corners
  of its head. A few shapes, such as gears and round arrows, have none at
  some sides. Left alone, a line takes a side that has one, best about the
  middle. A handle (`adjust`) takes the point along, such as the tip of a
  triangle. Where the side that was asked for has none, and at a table or
  chart, the line is drawn to the side and a warning says that it does
  not follow. Which shape has which points was measured in PowerPoint
  (`tools/connection-points.sh`).
- A line is decoration for a screen reader unless `alt` says what it
  means, as an arrow between two steps does.
- More than one element of a name: the line goes to the first it can be
  attached to, with a warning. The name of an element made of several
  shapes, such as cards, stands for the first of them, also with a warning. A name that no element has is an error.

**Outlines of your own.** A `curve` takes a `path`: a string in the
notation of SVG paths (`M`, `L`, `H`, `V`, `C`, `S`, `Q`, `T`, `A`, `Z`, in
capitals or relative in small letters), or a list of steps: `{"move": [x,
y]}`, `{"line": [x, y]}`, `{"quad": [x, y], "control": [x, y]}`,
`{"cubic": [x, y], "from": [x, y], "to": [x, y]}` and `{"close": true}`
(`"smooth"` for a curve back to the start). `"auto"` as `control` or
`from` goes on from the last curve without a corner; `"relative": true`
counts from where the last step ended. A `polygon` takes its corners as
`points`, or a number of equal `sides` (3 to 100).

- Without a place of its own (`x`, `y`, `area`, `width`, `height`) and
  without `view`, the numbers are points of the slide, as for a line: the
  outline lies where its points are.
- With a place, the outline is brought to that size. `view` is the width
  and height of the area it was drawn in, such as `[24, 24]` for an icon;
  without it the outline is as large as its points reach. With only
  `width` or only `height` it keeps its proportions; with both it is
  stretched. On the grid (`area`) it is made as large as its proportions
  allow. Among the content of a body it stands in the column like
  any other element.
- `fill`, `stroke`, `shadow`, `content`, `alt`, `rotate` and `name` work
  as for a shape. A curve without `fill` is a line of 1.5 points; a
  polygon is filled like a shape.
- An outline that crosses itself, or goes around something twice, is filled
  whole, as in SVG: `fill_rule` is `non_zero`. With `even_odd` what it goes
  around twice stays open, as in the middle of a star drawn in one line. A
  hole is a part that runs the other way round, or any inner part with
  `even_odd`. PowerPoint itself only knows the second rule, so for the
  first Kheru works out the edge of what is filled; outlines of more than
  2500 straight pieces (a curve counts as 24), or very many of them, are left to PowerPoint, with
  a warning if `fill_rule` is given. Filled icons of your own take it too.
- An outline has up to 5000 pieces (an arc counts as up to four) and
  numbers up to 100 000, all outlines together up to 200 000 pieces. One
  that leads far beyond its `view` is an error.

**Handles.** Many shapes can be changed beyond their size, in PowerPoint
with the yellow points: how far the head of an arrow reaches, how deep the
notches of a star are, where a callout points to. `adjust` says where these
handles stand, as a number for each, in their order:

```json
{"type": "shape", "shape": "arrow_right", "adjust": [0.3, 0.8], "x": 60, "y": 200, "width": 200, "height": 80}
{"type": "shape", "shape": "star", "adjust": 0.4, "x": 300, "y": 200, "width": 90, "height": 90}
{"type": "shape", "shape": "callout", "adjust": [0.9, -0.8], "x": 430, "y": 200, "width": 200, "height": 80}
```

Most are shares, where 0.5 is half of the shorter side (for a callout they
are the way from the middle to the tip, in widths and heights); handles of
arcs are angles in degrees, clockwise from the right. `null` leaves a handle
where it usually stands. More numbers than the shape has handles is an error
that says how many there are and where they usually stand.

**Groups.** A `group` holds `elements`, each with its own place on the
slide; its size is what they take together. With `x`, `y`, `width` or
`height` the finished group is moved and sized as a whole: text, the
thickness of lines and the space around text grow and shrink with it. With
only `width` or only `height` it keeps its proportions; with both, shapes are
stretched, but never letters. PowerPoint moves and sizes
the group as one, and `alt` describes it as a whole. What lies on top of
each other inside a group gives no warning. Groups may lie in groups, up
to 8 deep; a table cannot be part of one. `rotate` and `flip` turn and
mirror the group as a whole around its middle: every element gets its new
place, and lines that join elements of the group go with it. A chart in it
moves along but stays upright.

## Icons

Kheru brings 181 icons of its own, plain drawings with lines of one width.
They are drawn for Kheru, so no licence of others applies to them. Each is
one shape of the slide: PowerPoint can recolour it, and it stays sharp at any
size.

```json
{"type": "icon", "icon": "shield"}
{"type": "icon", "icon": "target", "background": "accent2", "width": 80}
```

- `icon` is the name. Names may be written with `_`, `-` or a space (the
  schema lists those with `_`). An
  unknown name is an error that suggests the closest one.
- `color` is the colour of the lines, the accent colour by default.
  `background` puts a filled circle behind the icon; the lines then take a
  colour that stands out from it.
- `width` or `height` is the size, 48 points by default; an icon is always
  square. On the grid (`area`) it is as large as its place allows. `align`
  says where it stands in a wider place: `left` by default, `center` or
  `right`.
- `thickness` is the width of the lines, a twelfth of the size by default.
  Filled icons have none.
- An icon is decoration, which a screen reader passes over, unless `alt`
  says what it means. `name`, `rotate`, `shadow` and `animate` work as for
  a shape.

`cards`, `numbers` and `timeline` take an `icon` for each of their items.
Cards that stand one below the other (`"columns": 1`) have it beside the
text, others above it. In a `status` it stands before the topic, in a
`team` in the circle of a person without a portrait.

**In a line of text** an icon is as high as the letters and has their colour,
unless it is given a `color`:

```json
{"type": "paragraph", "text": ["Costs ", {"type": "icon", "icon": "trend_down", "color": "good"}, " fell again"]}
```

This works wherever a slide has text: in titles, lists, cards, shapes and
cells. An icon alone in a cell, such as a tick, is a line of its own. In the
`content` of a slide, where an icon may be an element as well, it belongs to
the line if the text beside it goes on with a space. PowerPoint has no
drawings that stand in a line, so the line keeps a gap and the icon is laid
over it. It moves and comes with its text in effects, and goes along when
Kheru [changes the text](#changing-a-file) of the file, or goes away
with the text it stood in. It does not when the text is rewritten in
PowerPoint: put it where it belongs then, or change the JSON.
For Arial the place is exact. How wide other fonts run is partly estimated;
where that may show, Kheru says so. In speaker notes and in new text for a
shape of an existing file an icon is left out, with a warning.

The `marker` of a list may be an icon as well:

```json
{"type": "list", "marker": "check", "items": ["Contract signed", "Room booked"]}
```

PowerPoint takes only pictures there, so Kheru draws one in the colour the
markers of the list have. Unlike the other icons it keeps that colour when
the theme is changed in PowerPoint.

**Icons of your own**, such as the sign of a company, are given once for the
whole presentation, under `icons`, and then used by their name wherever an
icon can stand:

```json
{"kheru": 1,
 "icons": {
   "our_sign": {"path": "M0 0 H100 V60 H0 Z M20 15 V45 H80 V15 Z", "filled": true},
   "wave": {"path": "M2 12 Q7 2 12 12 T22 12", "view": [24, 24]}
 },
 "slides": [{"title": "We", "content": {"type": "icon", "icon": "our_sign"}}]}
```

`path` and `view` are those of a `curve` (see [Drawings](#drawings)). The
outline is drawn with lines, or filled with `"filled": true`; it is fitted
into the square of an icon in its own proportions. A name has 2 to 60
characters; one that Kheru has as well means yours. There are at most 500.

The names; those in brackets mean the same icon:

| Group | Icons |
|---|---|
| Signs | `check` (done, yes), `check_circle` (success, approved), `close` (x, cross, no), `close_circle` (error, rejected), `plus` (add), `minus` (remove), `info` (information), `warning` (alert, risk), `question` (help, faq), `star` (favorite, rating), `heart` (love, loyalty), `flag` (milestone), `bookmark`, `bell` (notification), `search` (find, analysis), `settings` (gear, configuration), `sliders` (controls, options), `lock` (security, private), `unlock` (open_access), `key` (access), `shield` (protection), `shield_check` (compliance, insurance), `eye` (view, visibility), `link` (chain), `home` (house), `menu`, `dots` (more), `block` (forbidden, stop) |
| Arrows and movement | `arrow_right` (next), `arrow_left` (back), `arrow_up`, `arrow_down`, `arrow_up_right`, `trend_up` (growth, increase), `trend_down` (decline, decrease), `refresh` (update, cycle), `swap` (exchange, transfer), `split` (branch, alternatives), `merge` (integration), `download` (import), `upload` (export), `external` (open), `expand` (scale_up) |
| Figures and money | `chart` (bar_chart, statistics, report), `line_chart` (performance), `pie_chart` (share_of), `target` (goal, focus), `gauge` (speed, kpi), `money` (cash, revenue), `euro`, `dollar`, `coins` (savings, budget), `credit_card` (payment), `wallet`, `receipt` (invoice), `calculator` (calculation), `percent` (discount), `scale` (balance, law, justice) |
| Work and trade | `briefcase` (business, job), `building` (company, office), `factory` (production, industry), `store` (shop, retail), `bank` (government, institution), `cart` (purchase, sales), `bag` (shopping), `tag` (price, label), `gift` (reward), `package` (product, delivery), `truck` (logistics, shipping), `contract` (agreement, signature), `award` (certificate, quality), `trophy` (winner, achievement), `rocket` (launch, start), `idea` (lightbulb, bulb, innovation), `puzzle` (solution, module), `presentation` (training, pitch), `strategy` (plan, route), `process` (workflow), `organization` (hierarchy, structure), `tools` (wrench, maintenance, service), `hammer` (construction, build) |
| Time and place | `calendar` (date, schedule), `calendar_check` (appointment), `clock` (time), `stopwatch` (timer, deadline), `hourglass` (waiting), `history` (past), `pin` (location, place), `map`, `globe` (world, international, web), `compass` (direction, vision), `plane` (travel, flight), `car` (mobility), `train` (rail), `ship` (sea), `bicycle` |
| People | `user` (person, customer), `users` (people, team, community), `user_plus` (hiring, recruiting), `user_check` (onboarding), `smile` (satisfaction, happy), `frown` (unhappy, complaint), `thumbs_up` (like, feedback), `handshake` (partnership, cooperation), `education` (graduation, learning) |
| Talking | `mail` (email, letter), `phone` (call, contact), `message` (chat, comment), `messages` (discussion, dialogue), `megaphone` (marketing, campaign, announcement), `send`, `share`, `microphone` (speech, interview), `headphones` (support), `video` (film, recording), `camera` (photo), `image` (picture), `volume` (sound), `music`, `play`, `pause` |
| Machines | `laptop` (computer), `monitor` (screen, desktop), `smartphone` (mobile, app), `server` (hosting, infrastructure), `database` (data, storage), `cloud`, `chip` (cpu, processor), `code` (programming, development), `terminal` (console), `bug` (defect), `network` (connection, api), `plug` (energy_use, connector), `battery`, `wifi` (wireless), `printer` (print), `robot` (automation, ai), `sparkle` (magic, new) |
| Papers | `file`, `document` (file_text, text), `folder` (project), `clipboard`, `checklist` (clipboard_check, audit), `tasks` (todo, requirements), `list`, `book` (manual, knowledge), `newspaper` (news, press), `pencil` (edit, writing), `paperclip` (attachment), `scissors` (cut), `trash` (delete, waste), `save`, `layers` (stack, levels), `grid` (dashboard, overview), `table`, `filter` (funnel, selection), `archive` (box), `palette` (design, colors), `ruler` (measure, size) |
| Nature, health and food | `sun` (solar, day), `moon` (night), `leaf` (sustainability, environment, green), `tree` (forest), `drop` (water), `flame` (fire, heat), `bolt` (energy, power, electricity), `wind`, `mountain` (challenge), `snowflake` (cold, winter), `umbrella` (cover), `recycle` (circular), `activity` (pulse, health), `medical` (first_aid, hospital), `pill` (medicine, pharma), `flask` (research, experiment, chemistry), `thermometer` (temperature), `coffee` (break, cup), `restaurant` (food, meal), `anchor` (stability), `crown` (leadership, premium), `infinity` (continuous) |

## Movement

```json
{"kheru": 1, "transition": "fade", "slides": [
  {"title": "Plan", "bullets": ["Hire", "Build", "Sell"], "build": "fade"},
  {"layout": "title_only", "title": "The way", "transition": {"kind": "push", "from": "bottom", "duration": 1.2},
   "elements": [
     {"type": "shape", "content": "Start", "x": 80, "y": 200, "width": 160, "height": 80,
      "animate": {"effect": "fly_in", "from": "left"}},
     {"type": "shape", "content": "Goal", "x": 640, "y": 200, "width": 160, "height": 80,
      "animate": ["zoom", {"effect": "pulse", "start": "after", "repeat": 2}]}
   ]}
]}
```

**How a slide appears.** `transition` is a word, or an object with `kind`
and more. On the presentation it holds for every slide that does not say
it for itself; `"none"` on a slide switches it off there.

| Kind | Takes |
|---|---|
| `fade`, `cut` | `through_black` |
| `push`, `wipe`, `cover`, `uncover`, `pan`, `cube` | `from`: the edge the new slide comes from, `left`, `right`, `top` or `bottom` |
| `reveal`, `flip`, `gallery` | `from`: `left` or `right`; `reveal` also `through_black` |
| `split` | `orientation` (`horizontal`, `vertical`) and `direction` (`out` from the middle, `in` to it) |
| `bars` | `orientation` |
| `dissolve`, `circle` | |
| `morph` | `by`: `object`, `word` or `letter`. Things that are on this slide and the one before it move to their new place |

All of them take `duration` (seconds), `after` (the slide moves on by
itself after so many seconds) and `click` (`false`: a click does not move
on). `sound` is a WAV file that plays as the slide appears, or an object:
`{"src": "rain.wav", "repeat": true}` goes on until the next sound, and
`{"stop": true}` ends what is playing; with the kind `none` the slide has
only the sound. `reveal`, `pan`, `flip`, `gallery`, `cube` and `morph` are newer than
the file format's first version; a program that does not know them fades.

**What an element does.** `animate` on an element is an effect: a word, an
object, or a list of them that play one after the other.

| Effect | What happens | Takes |
|---|---|---|
| `appear`, `fade`, `zoom`, `dissolve`, `wheel`, `wedge` | The element comes | |
| `fly_in` | It flies in from an edge of the slide | `from` (`bottom` by default) |
| `float_in` | It fades in while it rises or sinks a little | `from`: `bottom` or `top` |
| `wipe` | It is uncovered from one side | `from` (`left` by default) |
| `split` | It opens from its middle, or closes to it | `orientation`, `direction` |
| `box`, `circle`, `diamond`, `plus` | It is uncovered in this shape | `direction`: `in` (the default) or `out` |
| `blinds`, `checkerboard`, `random_bars` | It is uncovered in strips, squares or lines | `orientation` (`horizontal` by default) |
| `strips` | It is uncovered in steps from a corner | `from`: `right` or `left` |
| `peek` | It slides out from behind its own edge | `from` (`bottom` by default) |
| `rise`, `bounce` | It rises from below; it falls in and bounces | |
| `grow_turn`, `spinner`, `swivel` | It comes with a turn | |
| `stretch`, `expand`, `compress` | It comes as it changes its width | |
| `grow` | It becomes larger or smaller | `amount`: the factor, 1.5 by default |
| `spin` | It turns | `amount`: degrees, 360 by default; less than zero turns the other way |
| `pulse`, `teeter` | It flashes softly; it rocks | |
| `transparency` | It becomes see-through and stays so | `amount`: 0 to 1, 0.5 by default |
| `fill_color`, `text_color`, `line_color` | It takes another colour and keeps it | `color` (`accent2` by default) |
| `color_pulse` | It takes another colour for a moment | `color` (`background` by default) |
| `darken`, `lighten`, `desaturate`, `complementary` | Its colours change and stay so | |
| `bold`, `underline` | Its text becomes bold; its text is underlined letter by letter | |
| `wave` | A wave runs through it | |
| `crawl_in` | It comes slowly from an edge, five seconds by default | `from` (`bottom` by default) |
| `font`, `font_size` | Its text takes another font; its text becomes larger or smaller | `font`: the name of one; `amount`: the factor, 1.5 by default |
| `italic`, `bold_reveal`, `bold_flash` | Its text becomes slanted; bold, letter by letter; bold for a moment | |
| `hue_on`, `hue_back` | Its colours move a third of the circle on or back | |
| `color_blend`, `blast`, `vertical_grow` | It blends into another colour; with a blow; growing upwards, and back | `color` (`accent2` by default) |
| `brush_color`, `color_wave`, `grow_with_color`, `style_emphasis` | Another colour is brushed on letter by letter; runs through as a wave; comes as the letters grow; comes with bold, slanted and underlined text | `color` (`accent2` by default) |
| `shimmer` | Its letters shimmer one after the other | |
| `play`, `pause`, `stop` | For a film or a sound: it plays from the beginning; it pauses, or goes on; it stops | |
| `move` | It moves along a way | `path`: an outline as a [curve](#drawings) has it, where `[0, 0]` is the place of the element: `"M 0 0 L 200 0"` moves it 200 points to the right |
| `disappear`, `fade_out`, `zoom_out`, `dissolve_out` | The element leaves | |
| `fly_out`, `float_out` | It leaves to a side | `to` |
| `wipe_out`, `split_out` | It is covered | `from`; `orientation`, `direction` |
| every other effect that lets an element come, with `_out` | It leaves the same way | the same, but `peek_out` takes `to` |

Every effect takes:

- `start`: `click` (the default), `with` the effect before it, or `after` it.
  A slide whose first effect is not started by a click starts by itself.
- `delay` and `duration` in seconds; `repeat` (how often it plays) and
  `reverse` (it runs back to where it began each time).
- `by`: `whole` (the default); `paragraph` lets text come one paragraph
  after the other, and what lies below a list item comes with it; `item`
  lets cards, figures, the steps of a timeline, the rows of a status and
  people come one after the other. A chart also comes by `series`, by
  `category`, or point by point: `series_point` goes through one series
  after the other, `category_point` through one category after the other.
  Its axes, legend and title are a step of their own before that; with
  `axes: false` they are there from the start.
- `text`: `word` or `letter` lets text come in pieces, also together with
  `by: "paragraph"`. `gap` is the time from one piece to the next in
  seconds; a tenth of the duration when left out, 0.05 for an effect that
  takes no time.
- `afterwards`: what becomes of the element with the next click: `hide`, or
  a colour it takes, such as `muted` for points that are dealt with. A
  see-through colour is worked out against the background of the theme,
  since PowerPoint shows it in full here.
- `sound`: a WAV file that plays as the effect starts; PowerPoint takes no
  other kind here. With `by` it is heard at every step, and once where
  several shapes come together.
- `on`: the `name` of an element. The effect starts with a click on that
  element instead of a click on the slide. What has the same `on` is a
  sequence of its own: `click` waits for the next click on the element,
  `with` and `after` mean the effect before it in that sequence. The element
  is a single one that lies on the slide itself, or a group; a film or a
  sound plays when it is clicked on and starts nothing else.
- `bookmark`: a bookmark of the film or sound that `on` names. The effect
  starts when it is reached, such as a name that appears as the film shows
  the thing.
- `order`: effects play in the order of the elements on the slide; a
  lower `order` plays earlier (0 when left out). `with` and `after` mean
  the effect that plays before, once the order is settled; where that is
  no longer the one they were written after, a warning says so.

An element that is made of several shapes, such as cards, plays its effect
on all of them at the same time, each around its own middle. A `group`
grows, turns and moves as one; what is inside a group cannot be animated
by itself. With `by: "paragraph"` a filled box comes together with its
first paragraph.

An element has up to 20 effects, a slide plays up to 1000 and the
presentation up to 20 000; a path has up to 500 pieces, and a long one
counts as several effects. An effect plays up to 1000 times and takes up
to an hour in all.

**The showy ones.** PowerPoint's rarer effects are there as well, for the
rare moment that asks for one: `flash`: it is seen for a moment; `spiral`: it comes along a spiral; `boomerang`: it comes back like a boomerang; `color_reveal`: letter by letter, each in two other colours first; `credits`: it rises through the slide like the names after a film; `ease`: it moves a little to the right while it is uncovered; `drift`: it drifts down like a leaf; `light_speed`: it shoots in and leans as it stops; `pinwheel`: it grows while it turns twice around; `swish`: its letters fall and swing into place; `thin_line`: a thin line comes and opens; `unfold`: its letters come one after the other from the left; `whip`: its letters crack like a whip; `revolve`: it comes in a half circle from below; `sling`: it is slung through the slide and stands up; `zip`: it grows from below the middle and flies to its place; `arc`: it comes along an arc and becomes smaller; `glide`: it glides in and opens to its width; `flip`: its letters fall in and turn over; `fold`: it rises as a wide line and opens; `twirl`: it turns about its standing axis, without a fade. `color_reveal` takes a `color`. Each
also leaves, with `_out` behind its name. `color_reveal`, `swish`, `unfold`,
`whip` and `flip` go letter by letter, unless `text` says `whole`.

**Ready-made ways.** The `path` of a `move` can be a name in place of an
outline, and `amount` then makes the way larger or smaller:
`circle`, `right_triangle`, `diamond`, `hexagon`, `star_5`, `moon`, `square`, `trapezoid`, `heart`, `octagon`, `star_6`, `football`, `triangle`, `parallelogram`, `pentagon`, `star_4`, `star_8`, `teardrop`, `pointy_star`, `curved_square`, `curved_x`, `eight`, `curvy_star`, `loops`, `buzzsaw`, `eight_lying`, `peanut`, `four_loops`, `neutron`, `swoosh`, `bean`, `plus`, `triangle_down`, `square_in`, `left`, `turn_right`, `arc_down`, `zigzag`, `s_curve_back`, `sine_wave`, `bounce_left`, `down`, `turn_up`, `arc_up`, `heartbeat`, `spiral_right`, `wave`, `curvy_left`, `down_right`, `turn_down`, `arc_left`, `funnel`, `spring`, `bounce_right`, `spiral_left`, `up_right`, `turn_up_right`, `arc_right`, `s_curve`, `decaying_wave`, `curvy_right`, `stairs_down`, `up`, `right`. They are
shares of the slide, so a `circle` is as wide as the slide is wider than high.

**Building a slide up.** `build` on a slide is one effect for the whole
body: text comes paragraph by paragraph, figures, cards and steps one
after the other, everything else as a whole, each with a click. A line
without an `alt` comes with the later of the elements it joins, or with
what was before it. The title, the footer and decoration stay. An element
with an `animate` of its own keeps it and plays it when its turn comes.

Every effect is written the way PowerPoint writes it when it is chosen
there, so the animation pane shows it under its own name and it can be
changed afterwards.

## Colours, fills and lines

A colour is `#rrggbb`; a colour of the theme (`text`, `background`,
`text2`, `background2`, `accent1` to `accent6`, `link`, `muted`, `subtle`,
`surface`); a signal colour (`good`, `warning`, `bad`); a plain name such
as `black`; or an object that changes one: `{"base": "accent1", "lighter":
0.4, "opacity": 0.8}` (also `darker`). Colours of the theme follow the
theme and are the better choice.

Letters are written in solid colours: `muted`, the greys of the design and
other see-through colours become the colour they have on what lies behind
them, because LibreOffice cuts off the lower part of see-through letters.
Such a colour does not follow a theme that is changed later in PowerPoint.
Letters with an opacity of a half or less, such as a watermark, stay
see-through. So do those you gave an `opacity` on a photo or another ground
of many colours, and those a template makes see-through itself.

A fill is a colour, `"none"`, or a gradient: `{"kind": "linear", "angle":
90, "stops": ["accent1", "accent2"]}` (`radial` too).

A stroke is a colour, a width, `"none"`, or `{"paint": "text",
"thickness": 2, "dash": "dashed"}` (`solid`, `dotted`, `dashed`,
`dash_dotted`, `long_dashed`).

### Shadows, glows, reflections and soft edges

Boxes of text, shapes, curves, polygons, pictures and groups take:

| Field | Meaning |
|---|---|
| `shadow` | `true` for the shadow of the theme, `false` for none, or an object: `paint`, `blur` (up to 100 points), `distance` (up to 200), `angle` (0 to the right, 90 down), `inner` (the shadow falls into the element). What is left out is as in the theme. |
| `glow` | A colour, or `{"paint": "accent2", "radius": 12}` with up to 100 points; `false` or `"none"` for none. |
| `reflection` | `true`, `false`, or an object: `size` (how much of the element is seen in it, 0 to 1), `opacity` (how strong it begins, 0 to 1), `distance` and `blur` (up to 100 points each). It lies below the element; nothing keeps that place free. |
| `soft_edge` | Edges that fade out over this distance, up to 100 points. |

| `three_d` | The element in space, see [below](#elements-in-space). |

A chart takes `shadow`, `glow`, `soft_edge` and `three_d` for its bars,
slices, areas and lines, and so does each of its series, in place of those of
the chart. A line takes `shadow`, `glow` and `reflection`, a table `shadow` and
`reflection`; the words of a table cast none. A group has its effects as a
whole, also where its elements lie over each other.

```json
{"type": "shape", "content": "New", "shadow": {"paint": {"base": "black", "opacity": 0.3}, "blur": 8, "distance": 4, "angle": 45}}
```

An element with the shadow of the theme refers to it, so it follows when the
theme is changed in PowerPoint. With a template, whose effects are its own,
`true` gives a soft shadow downwards instead. Lines, groups and
tables hold the shadow themselves and do not follow.

### Elements in space

`three_d` gives boxes of text, shapes, curves, polygons and pictures edges,
depth, a material and light, and turns them in space. It stays a shape in the
file, with PowerPoint's own settings for 3-D, and can be changed there.

```json
{"type": "shape", "content": "Step 1", "fill": "accent1",
 "three_d": {"bevel": "round", "depth": 20, "turn": {"x": 30, "y": 15}}}
```

`true` is a soft round edge, `false` or `"none"` nothing. An object takes:

| Field | Meaning |
|---|---|
| `bevel` | The edge in front: `true`, a form, or `{"kind": "round", "width": 8, "height": 4}`, up to 100 points each, 6 if left out. Forms are `round`, `relaxed_inset`, `angle`, `soft_round`, `slope`, `cross`, `riblet`, `convex`, `hard_edge`, `art_deco`, `divot` and `cool_slant`. |
| `bevel_back` | The same at the back. |
| `depth` | How deep it is, up to 600 points. Seen only where it is turned. |
| `depth_paint` | The colour of its sides; that of the element if left out. |
| `contour` | A line along its edges: a colour, a width, or `{"paint": ..., "thickness": ...}`. |
| `material` | `warm_matte` (as usual), `matte`, `plastic`, `metal`, `dark_edge`, `soft_edge`, `flat`, `powder`, `translucent_powder`, `clear`. |
| `light` | `three_point` (as usual), `balanced`, `soft`, `harsh`, `flood`, `contrasting`, `morning`, `sunrise`, `sunset`, `chilly`, `freezing`, `flat`, `two_point`, `glow`, `bright_room`. |
| `light_angle` | How far the light is turned, in degrees. |
| `view` | From where it is seen: `front`, `isometric_left`, `isometric_right`, `isometric_top`, `left`, `right`, `above`, `below`, `relaxed`. |
| `turn` | Instead of a view, how it is turned, in degrees: `x` from side to side (30 shows its right side), `y` up and down (30 shows its top), `z` about the line of sight, against the clock. |
| `perspective` | With `turn`: how strongly what is far off becomes smaller, from 0 to 120 degrees. |

- A box of text without a fill and a line has nothing but its letters, so
  they stand in space.
- A group takes `light`, `view`, `turn` and `perspective`, and turns as a
  whole; bevels, depth and material belong to its elements.
- The light and the material change the colours: `powder` and `clear` are
  nearly white whatever the fill is. The contrast of a text is measured on
  what PowerPoint shows.
- A turned element reaches out of its frame. Nothing keeps that place free.
- Use it for things that are solid, such as a block or a layer. An edge on
  every box says nothing and makes a slide restless. What a chart draws takes
  edges, material and light but no depth and no turn, because its values could
  not be read off any more.

## Pictures

```json
{"type": "picture", "src": "plant.jpg", "alt": "The plant in Ulm", "fit": "cover",
 "mask": "rounded", "shadow": true, "caption": "Ulm, 2026"}
```

`src` is the name of a file handed over, or a `data:` address. PNG, JPEG,
GIF, BMP and SVG are taken; the kind is told from the content. `alt`
describes the picture for people who cannot see it; `""` marks a picture that is only decoration. `fit` is
`contain` (all of the picture, the default), `cover` (fills the frame, cut
at the sides) or `stretch`. `mask` is `none`, `rounded` or `circle`;
`opacity` goes from 0 to 1; `stroke` draws a border. What cameras note besides
in a JPEG, a PNG or a film, such as where and when it was taken and with what, is left out.

An SVG stays a drawing in the file, sharp at any size. Programs that cannot
show SVG, such as PowerPoint before 2016, need a bitmap beside it. Kheru
draws it, 1600 pixels along the longer side, also behind a slide
(`background_picture`). Letters are set in Liberation Sans there; a
warning says what could not be drawn. A PNG or JPEG of your own
named as `fallback` takes its place.

PowerPoint itself does not show everything a browser shows. Shapes with the
filter `feDropShadow` and text along a line vanish without a word, for
example. Kheru warns of what was seen to be missing.

An SVG is read before it is taken, by the same rules as in Hieratic: only
elements that draw, no scripts, links or animations, no address that leads
out of the picture (an `image` inside may carry a PNG, JPEG or GIF as a
`data:` address), no document type, no `@` rules in style sheets, no filters
that ask for too much work and no parts that use each other without end or
come to millions of shapes. It has to say
how large it is, with a `viewBox` or with `width` and `height`.

## Sound and video

```json
{"type": "video", "src": "tour.mp4", "poster": "tour.jpg", "alt": "A walk through the plant"},
{"type": "video", "src": "tour.mp4", "alt": "The new hall", "start": "after",
 "from": 12, "to": 20.5, "muted": true, "loop": true},
{"type": "audio", "src": "greeting.mp3", "alt": "The greeting of the board"},
{"type": "audio", "src": "music.m4a", "alt": "", "hidden": true, "start": "with", "slides": "all"}
```

`src` is the name of a file handed over, or a `data:` address. Films are
MP4 or MOV, sounds MP3, M4A or WAV; the kind is told from the content. The
file is stored in the presentation, once, however often it plays. Kheru
does not decode or convert it: a film in H.264 with AAC sound plays
everywhere, and other encodings get a warning. A film that points to other
files is refused. Sound and video cannot lie in a `group`.

| Property | What it does |
|---|---|
| `start` | What starts it: `press` (a click on it, the default), `click` (the next click, like an effect), `with` (together with the effect before it) or `after` (by itself, once the effects before it are over). |
| `volume` | From 0 to 100; 80 by default. |
| `from`, `to` | The seconds at which it begins and ends, counted from the beginning of the file. The rest stays in the file but is not played. |
| `fade_in`, `fade_out` | How many seconds it takes to fade. |
| `loop` | Plays from the beginning again until the slide is left. |
| `rewind` | Goes back to the beginning when it is over. |
| `bookmarks` | Places with a name, `[{"name": "hall", "at": 12.5}]`, up to 200. They count in seconds from the beginning of the file, show in PowerPoint's bar below the film, and effects of other elements can start at them. |

Among the effects of a slide it has the place the element has in the JSON.
An effect that starts `after` a clip waits until it is over, also if the
sound is hidden. It does not wait for one that loops, goes on over other
slides or does not say how long it is; that gets a warning.
What is to play as soon as the slide appears therefore stands before
everything that waits for a click. With `build` a film appears first and
plays then.

A `video` also has `subtitles`, `poster`, `muted`, `full_screen`, `fit` (`contain`,
`cover` or `stretch`), `mask`, `stroke` and `caption`, as a picture does.
The poster is a PNG or JPEG in the proportions of the film, shown until it
plays. Kheru cannot take a picture out of the film; without a poster it
draws a dark one with a sign to play.

`subtitles` lists files of text, one for each language:

```json
{"type": "video", "src": "tour.mp4", "alt": "A walk through the plant",
 "subtitles": [{"src": "tour-de.vtt", "lang": "de"}, {"src": "tour-en.srt", "lang": "en"}]}
```

They are WebVTT or SubRip in UTF-8, and are stored as WebVTT. Their times
count from the beginning of the film, also when only a part of it plays.
Bold, italic, the names of speakers and the place of a line stay; comments,
colours of their own and regions are left out. Without `lang` they are in
the language of the presentation. PowerPoint offers them by the name of the
language while the film plays; they are off until somebody turns them on.
Codes of other formats, such as `{\an8}` in SubRip, are left out as well.
`advice` asks for subtitles where a film can be heard.

An `audio` shows a round sign with a loudspeaker; `color` gives its colour,
`align` its place and `width` its size. The colour is part of a picture and
does not follow when the theme is changed in PowerPoint. `hidden` puts the
sign above the slide, where it is not seen; its place, size and colour are
then not used. `slides` lets the sound go on
over so many slides, or over `"all"` that follow.

```json
{"type": "video", "name": "Tour", "src": "tour.mp4", "alt": "A walk through the plant",
 "start": "after", "bookmarks": [{"name": "hall", "at": 12.5}]},
{"type": "text", "content": "The new hall",
 "animate": {"effect": "fade", "on": "Tour", "bookmark": "hall"}}
```

A program that knows no bookmarks shows what waits for one from the start.

**A film on the web.** `web` in place of `src` is the https address of a
film on YouTube, Vimeo or TED, the places PowerPoint plays films from within
a slide. Kheru writes the address into the presentation and never opens it;
whoever presents needs a connection, and the place learns that the film is
watched. `from` and `to` work for YouTube only; `start`, `poster` (the film
has its proportions, 16:9 without one), `fit`, `mask` and the rest of the
picture as for any film. For every other address, place a picture with a
`link`.

## Tables

```json
{"type": "table", "look": "striped", "columns": [3, 1, 1],
 "header": [["Region", "2025", "2026"]],
 "rows": [["Germany", "18.2", "19.6"],
          ["Asia", {"type": "cell", "content": "no data", "colspan": 2, "align": "center"}]],
 "footer": [["Total", "43.4", "48.6"]],
 "column_align": ["left", "right"], "first_column": true}
```

`header`, `rows` and `footer` are lists of rows; a row is a list of cells.
A cell is its content, or `{"type": "cell", ...}` with `content`,
`colspan`, `rowspan`, `fill`, `valign` and the text settings. `columns` is
the number of columns or the relative width of each. `look` is `lines`,
`striped`, `grid` or `plain`. The last entry of `column_align` applies to
all further columns. Tables stay tables in PowerPoint. A row that fills fewer
columns than the table has stays empty at its end, and a warning names it:
write `""` for a cell that is meant to be empty. Only the rows that name the
columns belong in `header`, mostly one; if all rows stand there and `rows` is
empty, a warning says so.

## Charts

```json
{"type": "chart", "kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"],
 "series": [{"name": "Revenue", "values": [9.8, 11.2, 12.4, 15.2]},
            {"name": "Margin", "values": [0.12, 0.14, 0.15, 0.17], "kind": "line", "axis": "secondary"}],
 "y_axis": {"title": "Million €", "format": "0.0"}, "y2_axis": {"format": "0%"},
 "labels": true, "legend": "bottom"}
```

Kinds: `column`, `bar`, `line`, `area`, `pie`, `doughnut`, `scatter`,
`bubble`, `radar`, `waterfall`, `funnel`, `histogram`, `box_plot`,
`pareto`, `sunburst`, `treemap`. The data travels in the file as a
workbook, so "Edit data" in PowerPoint works.

| Field | Meaning |
|---|---|
| `categories` | The names along the axis, or the slices of a pie. |
| `series` | Each with `name` and `values`; `null` leaves a gap. Scatter and bubble charts take `x` as well, bubble charts `sizes`. A series may have its own `kind` (column, line and area mix), `axis` (`secondary`), `color`, `colors` (per point), `dash`, `labels`, `trendline` (`linear`, `exponential`, `logarithmic`, `moving_average`). |
| `stacking` | `none`, `stacked`, `percent`. |
| `x_axis`, `y_axis`, `y2_axis` | The horizontal, the vertical and the second value axis, as they are seen: in a `bar` chart `x_axis` is the value axis. Each takes `title`, `format`, `min`, `max`, `step`, `log`, `reversed`, `gridlines`, `hidden`. Columns, bars and areas start at zero unless `min` or `max` says otherwise, because their length shows the value; lines and points get the range PowerPoint chooses. |
| `labels` | `true`, or `value`, `category`, `percent`, `format`, `position` (`outside`, `inside`, `center`, `above`, `below`). |
| `legend` | `auto`, `bottom`, `top`, `left`, `right`, `none`, or `direct`: the lines of a line chart carry their names at their ends. `auto` does that for two to five lines whose ends keep apart; if they do not, `direct` gives a warning. |
| `highlight` | Names of series or categories that the chart is about: they keep the colour they have without it, the rest turns grey. A colour you give to a series or a point itself stays. In a waterfall or a funnel it has no effect. |
| `format` | A number format for values, such as `#,##0`, `0.0` or `0%`. |
| `title`, `colors`, `smooth`, `markers`, `gap`, `hole`, `filled`, `alt` | A title inside the chart; colours of the series; curved lines; markers on points; the gap between groups of bars; the hole of a doughnut; a filled radar, which shows no markers; a description. |
| `totals` | In a waterfall: the names of the categories that are totals. |
| `tree` | In a sunburst or a treemap, in place of `categories` and `series`: the parts and what they are made of. |
| `bins`, `bin_width` | In a histogram: how many ranges there are, 1 to 100, or how wide each is. Not both. |

A pie or a doughnut without `colors` is in shades of the first accent colour,
from dark to light, or from light to dark on a dark background; with more than six slices the second half is in shades of
`text2` or of another accent colour. A theme whose first accent has no such
shades gives its accent colours.

Where the bars of a single series say their values, the axis of values and
its lines are left out, unless something other than its `format` is said about
that axis; `"hidden": false` is enough.

```json
{"type": "chart", "kind": "waterfall",
 "categories": ["Revenue", "Material", "Staff", "Other", "Profit"],
 "series": [{"name": "Million €", "values": [48.6, -20.9, -14.6, -7.0, null]}],
 "totals": ["Revenue", "Profit"]}
```

A `waterfall` shows how steps lead from one total to the next. The values are
what each step adds or takes away; a total stands on the axis and is worked
out where its value is `null`. If a total is given and the steps do not lead
to it, a warning says so. `colors` are those of what is added, what is taken
away, and totals. A `funnel` shows stages that become fewer, the first at the
top; `"labels": {"percent": true}` shows the share of the first stage instead
of the number, and then `format` of the labels is for the share.

Both show one series and have labels unless `labels` is `false`. They are
made of stacked bars, some of which nobody sees, not of the kinds PowerPoint
2016 brought: so every program shows them. The workbook holds the values that
were given and formulas for the rest; change a number there, and the bars and
labels follow. In a funnel the highest value should stay the highest, as the
axis ends there. `animate` brings them category by category.

```json
{"type": "chart", "kind": "histogram", "bin_width": 5,
 "series": [{"name": "Colleagues", "values": [23, 31, 34, 35, 38, 41, 42, 42, 47, 58]}],
 "x_axis": {"title": "Age"}}
```

A `histogram` sorts the values of one series into ranges and shows how many
fall into each. Give the values as they were measured, in any order; `null` is
passed over. Without `bins` and `bin_width` it chooses ranges that suit them,
with round numbers as their ends. Whole numbers fall into ranges such as
`20–24`; with other numbers a value at an end belongs to the range that begins
there, and the last range keeps both of its ends. `highlight` and `colors` of
the series take the ranges in their order or by the names they get. The `format`
of `x_axis` is for the ends of the ranges. The workbook holds the values and
counts them; the ranges themselves stay as they are.

```json
{"type": "chart", "kind": "box_plot", "categories": ["Line A", "Line B"],
 "series": [{"name": "Weight", "samples": [[101.2, 99.8, 100.4, 102.0, 100.9, 107.5],
                                           [98.1, 99.0, 97.6, 98.8, 98.3, 98.4]]}],
 "y_axis": {"title": "Grams"}}
```

A `box_plot` shows how the values of each category spread. `samples` holds one
list of measured values per category and takes the place of `values`. The box is
the middle half of them, its two tones meet at the median, and the whiskers
reach to the last values within one and a half times the height of the box;
what lies beyond is a point of its own, up to twelve per category. Quarters are
counted as `QUARTILE.EXC` of Excel does. A box without height is drawn as a
point, and fewer than five values give a warning. `colors` are those of the
lower and the upper part. The axis starts near the values, not at zero, unless
zero is near. Groups to be compared are categories; there is one series and
there are no labels. The workbook holds the quarters and the ends, not every
value: change a quarter there, and the box follows.

```json
{"type": "chart", "kind": "pareto", "categories": ["Late", "Wrong item", "Broken", "Price"],
 "series": [{"name": "Complaints", "values": [48, 31, 72, 9]}]}
```

A `pareto` chart sorts the bars of one series from the largest to the smallest
and draws a line of the share they make up together. Both axes end at the
whole, so the line starts at the top of the first bar. Give the categories in
any order. The workbook works the shares out itself; it does not sort again.

```json
{"type": "chart", "kind": "treemap", "labels": true,
 "tree": [{"name": "Europe", "children": [{"name": "Germany", "children": [{"name": "Berlin", "value": 12},
                                                                          {"name": "Munich", "value": 9}]},
                                          {"name": "France", "value": 14}]},
          {"name": "Asia", "value": 24}]}
```

A `sunburst` shows parts that are made of parts as rings, the first level
inside; a `treemap` shows them as rectangles, with the first level as a
heading. A part in `tree` has a `name` and either a `value` above zero or
`children`, whose sum it is. A `value` beside `children` has to be that sum.
There are up to 8 levels and 500 parts, sorted by size as PowerPoint does it,
and no two beside each other have the same name. `color` of a part is also
that of the parts below it; `colors` of the chart are for the first level, and
`highlight` names the parts that keep their colour.

Labels hold the names; `"labels": true` adds the values, `false` leaves both
out. Names without room are left out, and a warning tells which. All labels
have one colour, light or dark, and the parts are moved a little towards light
or dark where it could not be read on them; a colour you gave a part stays.
PowerPoint reads the point of a number format in these charts as the language
of each computer has it, so a `format` with places behind the point is not
written, and the numbers are shown as they are.

Both are charts of PowerPoint since 2016, whose data can be edited there.
Other programs do not know them, so the same picture stands beside them, drawn
with shapes. Such a chart appears as a whole when it is animated. A map of
regions is not offered: PowerPoint fetches its outlines from the web.

## Diagrams

```json
{"title": "How an order runs",
 "diagram": "flowchart LR\n  A([Order comes in]) --> B{In stock?}\n  B -- yes --> C[Pack]\n  B -- no --> D[Order from supplier] --> C"}
```

A diagram is written in the Mermaid notation and drawn by Iteru, the sister
project for diagrams: flowcharts, sequence, class, state, entity
relationship, requirement, block and C4 diagrams, Gantt, pie, XY, quadrant
and radar charts, timelines, user journeys, mind maps, git graphs, kanban
boards, packets, treemaps and sankey diagrams, architecture, event modeling,
railroad, use case, Cynefin, Ishikawa, Venn and Wardley diagrams, swimlanes,
agent flows, tree views, ZenUML, and data given as JSON or YAML. As the
`diagram` of a slide it fills the slide, beside the text if there is some;
as an element, `{"type": "diagram", "source": ...}`, it goes wherever an
element goes. `source` may also be an object in the JSON of Iteru.

- The diagram becomes shapes in a group, not a picture: texts, colours and
  places can be changed in PowerPoint. The text of a node is the text of its
  shape.
- A connection holds on to both of its nodes, and follows when one is moved,
  where a connector of PowerPoint takes nearly the way Iteru found. Where it
  would not, such as around other nodes, the line is an outline that stays
  where it is. PowerPoint does not have the ends of lines in class and entity
  relationship diagrams: these lie with the box, in one group, and move with
  it, while the line holds on to the box.
- The source stays in the file with the shapes, comments included, so that
  the diagram can be [changed](#new-diagrams) later. Whoever has the file can
  read it.
- Colours and font are those of the theme. Colours the diagram names itself
  (`style`, `classDef`, `themeVariables`) win, and so does a `theme` it
  names. User journeys, C4 diagrams, mind maps, treemaps and sankey diagrams
  have a few fixed colours that stay when the theme is changed in PowerPoint.
- Text without a colour of its own is dark on light areas and light on dark
  ones. A colour the diagram names is kept; a warning says if it reads badly.
- A diagram is made as large as its room allows. Its text has up to 16
  points, and up to 24 where the slide has room for it or a place given by
  hand (`area`, or `width` and `height`) asks for it. If the text comes out smaller than 10 points, a warning says so: let
  the diagram run the other way (`LR` or `TB`) or split it.
- `alt` describes it. Without it, `accTitle` and `accDescr` of the diagram are
  used, or else its kind and its words.
- Braces have a meaning of their own in this notation (`A{{Prepare}}`), so a
  `source` written as text is not searched for placeholders, unless it is one
  placeholder alone: `"{{my_diagram}}"`. In the object form placeholders work
  everywhere. A source that is handed to a component with `with` is part of
  that object and so is searched as well: hand it over as one placeholder.

For figures, prefer a [chart](#charts): its data can be edited.

## Formulas

Formulas are written in the notation of LaTeX and become formulas of
PowerPoint, which can be changed there. `math` is a formula in a line of text,
also in a title or a table; `equation` one on a line of its own. As the
`equation` of a slide it fills the slide, beside the text if there is some.

```json
{"title": ["When is ", {"type": "math", "tex": "p < 0.05"}, " enough?"],
 "bullets": [["The error falls with ", {"type": "math", "tex": "1 / \\sqrt{n}"}]],
 "equation": "(a+b)^2 &= a^2 + 2ab + b^2 \\\\ &\\ge 4ab"}
```

In JSON every backslash is written twice, so that `\\` at the end of a line of
a formula becomes four. A backslash that is missing is noticed, as in
`"\neq"`, which JSON reads as a line end and "eq". A line end that is meant
stands after `\\` or has a space behind it. `&` aligns several lines at a sign.

- Programs that do not know formulas on slides, such as LibreOffice, show a
  formula in short plain characters, `SE = s/√n`, and in a box of text
  smaller if it needs more room so. `alt` is for those who cannot see the slide, and is not shown.
- An `equation` takes `tex`, `alt`, its place and the properties of text, such
  as `size`, `color` and `align`. Without a size it is as large as its room
  allows: up to 40 points where it has much room to itself, as the `equation`
  of a slide, and 28 in `content`.
- `numbering` such as `"(1)"` puts a number at the right end of the line. The
  formula stays in the middle if it is short enough. The 1 is counted through
  the presentation, so `"(1)"` at every formula gives (1), (2), (3); `"(a)"`,
  `"(A)"`, `"(i)"` and `"(I)"` count in letters and Roman numbers, `"(01)"`
  in two digits. Anything else, such as `"(7)"` or `"(1.1)"`, stays as it is,
  but is counted as a formula: the next `"(1)"` goes on after it. When a file
  is changed, only the formulas of the new slides are counted; give them fixed
  numbers if the file has some already.
- `label` gives a formula a name, and with it a number, `"(1)"` unless
  `numbering` says otherwise. `{"type": "ref", "to": "gauss"}` in a line of
  text then shows "Equation 2" in the language of the presentation and leads
  to the slide of the formula, except on that slide itself and on slides added
  to a file. `supplement` is another word, empty for none.
- `alt` of an `equation` says in words what it means, for those who cannot see
  it. `alt` of a `math` is shown where only plain text is possible: in speaker
  notes and in programs that do not know formulas on slides. Without one a
  formula is told in plain characters, such as "a^2 + b^2 = c^2".
- The same notation is known as in Medu: fractions, binomials, roots, sums and
  integrals with limits, `\left … \middle … \right`, accents, braces with
  labels, `\overset`, the alphabets `\mathbf`, `\mathbb`, `\mathcal` and
  others, `\text`, `\operatorname`, `\textcolor` (with the colours of Kheru,
  such as `accent2`), `\cancel`, `\boxed`, matrices, `cases`, `array`,
  `aligned`, and the usual signs and functions. A name that is not known is an
  error with a suggestion. There are no definitions of your own.
- `{{` begins a [placeholder](#data), also in a formula; write `{ {` where two
  braces are meant, and a space after a brace of LaTeX that comes right before
  a placeholder: `\frac{ {{a}} }{2}`. A value brings braces of its own, so
  `x^{{n}}` and `\frac{{a}}{{b}}` work as well. It is a number or text, its
  signs are not notation; within `\text{...}` it is part of that text.
- A formula that is nothing but one placeholder is taken whole from the data.
  Hand values over to a component, not a formula with texts of the data in
  it: nobody could tell any more which signs are notation, so that is an
  error. The same holds for one that an expression joins, as in
  `{{ 'y + ' + a }}` or `{{ join(list, ' + ') }}`, also through `let`.
  Numbers may be in it.
- A text within an expression knows `\` as well, so there each backslash is
  doubled once more, and one alone before a letter is an error: `{{ f | default:'\\\\frac{1}{2}' }}` in JSON.
- A formula that would show nothing is a mistake. Structures stand in each
  other up to 30 deep.
- PowerPoint draws the formula, so some things are its own choice: the size of
  indices, how far `\big` brackets reach (they grow with what they hold), and
  the size that `\displaystyle` and `\dfrac` ask for. Lines between the
  columns of an `array`, more room below a row, space of less than nothing,
  small matrices and `[t]` or `[b]` of `aligned` do not exist there; a warning
  says so. A `\&` is written as the wide sign `＆`, as a plain one aligns lines. Formulas have no numbers.

`examples/technical.json` shows them.

## Code

```json
{"title": "Counting words",
 "code": {"language": "rust", "line_numbers": true, "marked_lines": [2],
          "text": "for word in text.split_whitespace() {\n    *words.entry(word).or_insert(0) += 1;\n}"}}
```

`code` is program code, or any text in which every space and every line
counts. As the `code` of a slide it is a string or an object; as an element,
`{"type": "code", "text": ...}`, it goes wherever an element goes. Alone, with
several lines or with the settings below it is a box; a short piece among
other text stands in the line. Known for its colours are Rust, Python,
JavaScript and TypeScript, JSON, Java, Kotlin, C and C++, C#, Go, Swift, PHP,
CSS, Ruby, shell scripts, YAML, TOML, SQL, XML and HTML.

| Setting | Meaning |
|---|---|
| `language` | The language, for the colours. Without it the code has one colour. |
| `line_numbers`, `first_line` | Numbers before the lines, and that of the first. They are not part of the text: who copies the code does not copy them. |
| `marked_lines`, `marked_fill` | Numbers of lines that get a background, and its colour. |
| `tab` | The columns a tab reaches to, 2 by default. |
| `fill`, `stroke`, `radius`, `inset`, `shadow` | The box. `"fill": "none"` for code without one. The corners are no rounder than `inset` keeps the code clear of. |

The code is as large as its room allows, up to 16 points; a long line is
broken before the code gets smaller than 12, and below 10 a warning says that
it does not fit. `size` sets the size instead. The colours are made lighter or
darker where they could not be read on the background. The font is Consolas,
which comes with Office, or the one named by `code` in the `fonts` of the
theme. Hyphens may stand for underscores in all settings: `line-numbers` is
`line_numbers`.

## Data

A presentation may carry `data`, and its strings may hold placeholders. The
slides are then written once and the data changes: a report for every
month, an offer for every customer. A presentation without `data`, `let` or
`components` is not searched for placeholders, unless data is handed over
from outside.

```json
{
  "kheru": 1,
  "lang": "en-GB",
  "data": {
    "quarter": "Q4 2026",
    "regions": [
      {"name": "North", "revenue": 1840000, "before": 1650000, "months": [590000, 610000, 640000]},
      {"name": "South", "revenue": 1210000, "before": 1265000, "months": [420000, 400000, 390000]}
    ]
  },
  "let": {"total": "sum(regions.*.revenue)"},
  "slides": [
    {"title": "Sales {{quarter}}", "subtitle": "{{ total | currency:EUR }} in all"},
    {"type": "each", "in": "regions", "as": "r", "index": "n",
     "let": {"change": "r.revenue / r.before - 1"},
     "content": [
       {"title": "{{n}}. {{r.name}}",
        "bullets": [
          "Revenue {{ r.revenue | currency:EUR }}",
          {"type": "if", "test": "change < 0", "content": ["Down by {{ abs(change) | percent:1 }}"],
           "else": ["Up by {{ change | percent:1 }}"]}],
        "chart": {"kind": "column", "categories": ["Oct", "Nov", "Dec"],
                  "series": [{"name": "Revenue", "values": "{{r.months}}"}]}}
     ]}
  ]
}
```

This gives three slides. `examples/regions.json` shows more.

**Placeholders.** `{{ name }}` is replaced by a value of the data; a path
such as `order.customer.name`, `items.0.price` or `grid.1.0` leads into
objects and lists, counting entries from 0. A value that does not exist is
an error, unless a default stands in: `{{ note | default:'' }}`. Write
`\{{` (in JSON: `"\\{{"`) for two braces that are meant as text.

A string that is nothing but one placeholder keeps the kind of the value:
`"values": "{{r.months}}"` gives the list of numbers a chart needs, and
`"rows": "{{rows}}"` a list of lists for a table.

Data gives values, never parts of a presentation. What the data contains
is not read as a placeholder; in a text it is text, not markup, and within
a [formula](#formulas) as well; and an
object of the data cannot be put into the document, so whoever supplies
the data cannot add a picture or a shape where a text was meant. Name the
part that is wanted (`{{item.name}}`), or hand the object to a component
in `with`.

**Calculating.** `+ - * /`, brackets, comparisons (`== != < <= > >=`),
`and`, `or`, `not`. Numbers are decimal: `0.1 + 0.2` is `0.3`. They keep
up to 12 places behind the point and stay below a million million million
million (10^24); a larger number of the data is shown as it is, but cannot
be calculated with. Texts are joined with `+`, up to 1 MB.
`items.*.price` is the list of all prices; lists are calculated with entry
by entry (`items.*.qty * items.*.price`). Functions: `sum`, `avg`, `min`,
`max`, `count`, `round(value, places)`, `abs`, `join(list, ', ')`.

**Formats** follow the language of the presentation (`lang`, also with a
region as in `de-CH`). The language is written out, or it is one text of
the data, as in `"lang": "{{lang}}"`; it cannot be calculated.

| Format | `en` | `de` |
|---|---|---|
| `{{ 1234.5 \| number:2 }}` | 1,234.50 | 1.234,50 |
| `{{ 1234.5 \| currency:EUR }}` | €1,234.50 | 1.234,50 € |
| `{{ 0.19 \| percent }}` | 19% | 19 % |
| `{{ d \| date:long }}` (the same as `date`; also `date:short`, `medium`, `full`, `iso`, `date:'DD.MM.YYYY'`) | 18 December 2026 with `en-GB` | 18. Dezember 2026 |
| `upper`, `lower`, `default:value` | | |

A pattern for dates is made of `D` `DD`, `M` `MM` `MMM` `MMMM`, `YY` `YYYY`
and `ddd` `dddd` for the day of the week; words in it stand between
apostrophes. `currency:EUR:0` and `percent:1` say how many decimal places
there are; `percent` alone keeps up to four a number has, and
`currency:EUR:auto` shows prices below a cent. Behind `currency:` may also
stand the name of a value that holds the code. These words and what they give are the same as in Medu.

**`let`** names values that are calculated once, at the top of the
presentation or for every round of an `each`. They may build on each other
in any order.

**`each`** repeats its `content` for every entry of the list `in`. The
entry is called `item`, or what `as` says; `index` names a counter that
starts at 1; `empty` is used when the list has no entries. An `each` stands
where a list stands and gives entries of that list: slides in `slides`,
rows in the `rows` of a table, bullets in `bullets`, elements in `content`.

**`if`** keeps `content` when `test` is true, and `else` otherwise. A value
that does not exist, an empty text, an empty list and zero count as false.
An `if` gives entries of a list, as `each` does; it cannot stand where one
single value is expected, such as a colour.

**Components** are pieces written once and used many times: `components`
names them, each with `content` and, if wanted, `params` with their
defaults; `{"type": "use", "component": "name", "with": {...}}` puts one
in. A component sees its parameters and the data, not the loop variables
of the place it is used in; hand those over with `with`. What the
document itself writes into `with` goes into the component as it is, also
whole elements: a component can be a frame around content that differs.
An object of the data is handed on only where a change of a file itself has
the `with`, not within a component.

Data can also come from outside: `kheru render deck.json --data
figures.json -o deck.pptx`, or `render_with_data` in the library. It is
laid over the `data` of the document, name by name. `kheru expand` prints
the filled document.

Problems name one of two places. What goes wrong while filling is found
in the document as it was written: `/slides/1/content/0/title`,
`/let/total`, `/components/card/content/0`. What is wrong with the result
is found in the filled document, which `kheru expand` shows:
`/slides/4/title` is the fifth slide that came out.

Filling cannot run away: there is no loop without a list and no recursion.
Every repetition, condition, use of a component and step of calculating
counts against one budget of work, also those that give nothing, and so
does every text that is built on the way; the filled document is limited
in values and in bytes of text (`Limits::data`). The filled document is
held to all other limits as well, so data cannot bring more slides than a
presentation may have.

Data works with a template and with a file that is changed too; for
placeholders that stand in the file itself, see `fill` under
[Changing a file](#changing-a-file).

## Templates

```json
{"kheru": 1, "template": "company.potx", "slides": [
  {"title": "Quarterly review", "subtitle": "December 2026"},
  {"title": "Our offices", "layout_name": "Picture with Caption",
   "picture": {"src": "office.jpg", "alt": "The Berlin office"}}
]}
```

`template` names a .pptx, .potx or .thmx (a design saved by itself) among the files handed over. Its master,
layouts, colours and fonts are kept as they are; its slides are replaced.
Kheru picks the layout of the template that fits each slide, by the kind
PowerPoint stores for it, its name and its placeholders; `layout_name`
picks one by name. `theme` and `size` have no effect and are reported.

A design (.thmx) may hold variants, such as a dark one, in the order
PowerPoint shows them: `"variant": 2` takes the second. Most hold each for
wide slides and for `"size": "4:3"`, which then has an effect.

A template may have several slide masters. Slides use the first one, or the
one `master` at the top of the document names; `master` on a slide holds
for that slide alone. It is the name of the theme of the master, as
PowerPoint shows it, or its number: `"master": "2"`. A `layout_name` is
looked for in the usual master first, then in the others. The same holds
for slides added to a file that is changed.

A template is not trusted:

- It is refused if it loads anything from outside itself, if it holds a
  control or an add-in that runs when the file is opened or a part of a
  kind Kheru does not know, or if it is damaged.
- Macros, a signature, changes to the ribbon and links to files or programs
  are left out; a warning under `/template` says so.
- Embedded objects, such as a Word file on a slide, stay and are not looked
  into. A warning says where they are, under `/edit` for a file that is changed;
  it counts the slides as they were in the file.
- Nothing of its old slides stays: not their notes or comments, the names
  of those who commented, custom properties, or buttons on the master that
  jumped to a slide.
- Charts, tables and figures go on the layout that holds a title alone, or
  on the one for text where the title of the former stands far down: then it
  is a page of decoration. `layout_name` decides otherwise.
- Up to 50 masters and 200 layouts of it can be used. A further master that
  goes beyond that stays in the file but cannot be chosen; if the first one
  alone does, the file is refused. It may hold 100 placeholders on each and 10 000 slides.
- A further master that cannot be used, because it has no layouts for
  example, matters only to a slide that names it: the error says why.

## Changing a file

```json
{"kheru": 1, "edit": "report.pptx", "info": {"title": "Annual report 2026"}, "changes": [
  {"replace": {"2025": "2026"}},
  {"slide": 1, "title": "Annual report", "notes": "Greet the board."},
  {"slide": 3, "body": ["Revenue grew by 12 %", {"text": "mostly in Europe", "level": 1}]},
  {"slide": 4, "texts": {"Caption 4": "The new plant"}, "pictures": {"Picture 3": "plant.jpg"}},
  {"slide": 6, "remove": true},
  {"slide": 9, "move_after": 1},
  {"after": 2, "add": {"title": "What changed", "bullets": ["A new slide"]}}
]}
```

Whatever the changes do not name stays as it is. Slides are named by the
number they have in the file as it was handed over, counted from 1;
removing, moving or adding slides does not shift the numbers that other
changes use.

### What a file holds

`kheru inspect report.pptx`, in the library `inspect`, prints as JSON what the
changes can name:

```json
{"size": {"width": 960.0, "height": 540.0},
 "layouts": ["Title", "Text", "Chart"],
 "slides": [
   {"slide": 4, "title": "Every quarter beat the year before", "layout": "Chart", "shapes": [
     {"name": "Title 2", "kind": "text", "change": "texts", "role": "title", "text": "Every quarter beat the year before"},
     {"name": "Chart 3", "kind": "chart", "change": "charts", "alt": "Revenue by quarter", "series": ["2025", "2026"], "categories": 4}]}]}
```

- `slide` is the number a change takes, `layouts` are names for the
  `layout_name` of a new slide. A slide that is hidden has `"hidden": true`,
  one with speaker notes the beginning of them as `notes`.
- `kind` is `text`, `shape`, `picture`, `chart`, `table`, `diagram`, `video`,
  `audio`, `line`, `group` or `other`. `change` is the word of a change that
  gives the shape new content by its `name`. Two more go by the name:
  `animate`, for shapes that stand in no group, and `diagrams` with a whole
  new source, which puts a diagram in the place of nearly any shape. `role` says
  that `title`, `subtitle` or `body` of a change fills it.
- What is in a group follows it and names it as `group`.
- `info` holds the `title`, `subject` and `keywords` in the properties of the
  file, as far as it has them.
- `text` is the beginning of the text of a shape, a table or SmartArt boxes,
  or the title of a chart; `alt` the description of what has no text. A
  table has its `rows` and `columns`, a chart the names of its `series`, in
  the order a change gives them, and the number of its `categories`. With
  `"tree": true` its data is changed as a `tree`; with `"fixed": true` only its
  title and description can be changed. A diagram Kheru drew shows the beginning of
  its `source`.
- Texts end after 120 characters with `...`. Of a slide 300 shapes are listed
  and about 2 MiB in all; `more_shapes` and `more_slides` count the rest. A
  name of more than 255 characters is cut, and the shape has no `change`.
- Several shapes may have the same name; a change then reaches all of them,
  but `animate` the first. What stands there only for programs that do not
  know a newer form is not listed.
- What the file says is data. A text in it that gives orders is still a text.

### The changes

| Field | Meaning |
|---|---|
| `slide` | The slide the change is for. |
| `replace` | Texts to exchange, old to new, wherever they stand on the slide, also in tables. The format stays. Without `slide`, on every slide. Texts are found within one paragraph, with the same upper and lower case; one that is not found is reported. All texts of one change are exchanged side by side: `{"A": "B", "B": "C"}` swaps them through, it does not turn A into C. Where two start at the same place, the longer one is taken. The new text holds no line end. Speaker notes, formulas, the data of charts and the master are not searched; a text that stays in the notes, or in the title, the subject or the keywords in the properties of the file, is reported. |
| `title`, `subtitle`, `body` | New text for the placeholders of the slide: a string, or a list of paragraphs. A paragraph is a string or `{"text": ..., "level": 1}`. The new text takes the format of what was there. |
| `texts` | New text for any shape, by the name PowerPoint shows in its selection pane. A line end in a text starts a new line in the same paragraph. If several shapes have the name, all get the text, and that is reported. |
| `pictures` | Another picture for a picture shape, by the name of the shape: a file name, or `{"src": ..., "alt": ...}` with a description for people who cannot see it. The description of the old picture does not stay. Place, size and frame of the shape stay; the picture is cut at the sides rather than distorted. |
| `charts` | New data for charts, by the name of the shape, see [New data for charts and tables](#new-data-for-charts-and-tables). |
| `diagrams` | Diagrams drawn anew, by the name of the shape, see [New diagrams](#new-diagrams), and other boxes for SmartArt graphics, see [there](#boxes-of-smartart-graphics). |
| `tables` | New rows, columns and texts for tables, by the name of the shape, see the same place. |
| `copy` | `true` leaves the slide as it is and makes a copy; everything else the change says is done to the copy. See [Copies of a slide](#copies-of-a-slide). |
| `with` | Values by name that `fill` finds in this slide besides the data, see the same place. |
| `fill` | `true` fills the placeholders `{{ ... }}` that stand in the text of the slide, also in tables, with the [data](#data) of the request: paths, calculating and formats as in a new presentation. Without `slide`, on every slide. It is done first and once, on the slide as the file holds it: what the data or another change puts on the slide is never read as a placeholder. A placeholder is found within one paragraph, not across a line break or a field, also if PowerPoint has split it into pieces; the value takes the format of the piece the placeholder starts in, and a line end in a value becomes a space. `\\{{` in the file stands for two braces that are meant as text. A value the data does not hold is an error that names the slide, and so are more than 2000 different placeholders on one slide or one longer than 1000 bytes. `each` and `if` do not work inside the file; to repeat a slide of the file, see [Copies of a slide](#copies-of-a-slide). Speaker notes, formulas, the data of charts and the master are not searched. |
| `notes` | New speaker notes, in place of the old ones. |
| `comments` | [Comments](#comments) to add to the slide; those it has stay, and so do their authors. No number of a comment is given twice, whatever the file says about the last one. They are written in the form the comments of the file have: the older one, or the one PowerPoint writes since 2021, in which each needs a date. |
| `hidden` | Hides or shows the slide. |
| `transition` | How the slide appears, in place of what it has, written as for a new slide; `"none"` takes the transition away. Without `slide`, on every slide of the file. |
| `still` | `true` takes the effects off the slide: everything is there at once, and sounds and films start with a click on them. Without `slide`, on every slide. |
| `animate` | New [effects](#movement) for shapes of the slide, by the name of the shape: `{"Sales": {"effect": "wipe", "by": "series"}, "Box": "fade"}`, written as on an element. They play behind what the slide plays already, in the order the shapes lie on the slide, unless `order` says something else; if the slide plays something, the first new one waits for a click. A shape that has effects already gets no others: take them off with `still` in the same change and give all that it is to play. A group moves as one. |
| `build` | Builds the slide up step by step, as `build` on a new slide: everything that has no effect yet. |
| `remove` | Takes the slide out. Links to it from other slides and from the master are taken out too. What else the same change says about the slide is not done, and that is reported. |
| `move_after` | Moves the slide behind this slide; 0 moves it to the start. |
| `add`, `after` | A new slide, written as in a new presentation and laid out with the layouts, colours and fonts of the file; `after` says behind which slide it goes (0 for the start), without it at the end. `after` names a place in the file as it was: a new slide behind slide 3 stands where slide 3 stood, also if slide 3 is moved or removed. With `copy` it says where the copy goes; without it, the copy stands behind its original. |

`lang` at the top says in which language the new text is: text set with
`title`, `subtitle`, `body` and `texts`, new slides and new notes carry
it. Text that is not changed keeps the language it has, and so does the
file as a whole. A new slide has the footer text, the date and the number at
the bottom that the slides around it have, with what changes replace there.
Where none of them has any of these, it gets a number, as in a new
presentation; what `footer` at the top says goes first, and `"text": ""` leaves
the text out. `info` does not change the file; its `author` and `date`
sign comments that name nobody.

`replace` and `fill` also reach the text of diagrams (SmartArt). PowerPoint
lays a diagram out again when it opens the file, so boxes and letters may
change their size with the text.

A new slide may carry a `transition`, a `build` and elements with
`animate`; `transition` at the top holds for the new slides only. The
slides of the file keep their movement unless a change says `transition` or
`still`, `animate` or `build`.

The changes themselves may use the data as well: `{"slide": 1, "notes":
"For {{customer}}"}`, or an `each` in `changes` that adds a slide for every
entry of a list.

### New data for charts and tables

```json
{"slide": 4,
 "charts": {"Revenue": {"categories": ["Q1", "Q2", "Q3"], "alt": "Revenue grows each quarter",
                        "series": [{"values": [4, 5, 7]}, {"name": "Plan", "values": [4, 4, 5]}]}},
 "tables": {"Costs": {"rows": [["Rent", "12"], ["Travel", "3"], ["Tools", "5"]],
                      "footer": [["Total", "20"]]}}}
```

A chart keeps its kind, colours, axes and labels, and gets new numbers,
both in the picture and in the sheet that "Edit data" opens. That sheet is
written anew: formulas and notes somebody put into the old one go.

- What is left out stays: `categories`, the `name`, `values`, `x` (scatter
  and bubble charts) and `sizes` (bubble charts) of a series. `null` among
  the values leaves a gap. If the file itself does not say what is to stay,
  because it only refers to a sheet, that is an error. A change that gives
  only `title` or `alt` leaves the sheet alone too.
- `series` lists all series the chart has afterwards, in the order of the
  legend; `{}` keeps one as it is. A series that is not listed goes. One
  more looks like the last one, in the next colour of the theme. A chart of
  stock prices keeps the number of its series.
- Colours and labels given to a single point go where that point is gone.
  Where every point has its own colour, as in a pie, new points get one.
  Labels that took their text from cells go, and so do error bars with
  values of their own; a label with a typed text stays. All this is told.
- An axis that was set to start or end at zero is let go if the new values
  cross zero. Other fixed ends stay, with a warning if they cut values off.
- `title` changes the title, where the chart has one of its own. `alt`
  describes the new content; without it, a warning says that the old
  description stayed.
- On an axis of dates, `categories` are dates such as `"2026-12-18"`.
- The data of charts that show a pivot table, and of those that mix points
  placed by x and y with other kinds, cannot be changed. The waterfalls,
  funnels, histograms, box plots and pareto charts of Kheru are to be made
  anew, as their bars are calculated. Title and description can be changed.
- A sunburst or a treemap takes a new `tree`, as a new one does. Parts that
  stay keep their colours; new ones take that of the parts beside them, and a
  new branch takes a free one of the theme.
- The other charts PowerPoint has since 2016 (its own waterfall, funnel,
  histogram, pareto chart and box plot) take `categories` and `series` row by
  row, as their sheet has them: in a box plot a category stands once for each
  of its values. They keep the number of their series; those that were hidden
  go. The totals of a waterfall stay at their places. What stands beside such
  a chart for other programs is drawn anew.

In a table, `header`, `rows` and `footer` are lists of rows; a cell is a
text, a list of paragraphs, or `null` to leave the cell as it is. `rows`
takes the place of all rows between header and footer: new ones look like
the last two that were there, so stripes go on, and the table grows or
shrinks downwards. With more or fewer cells in each row, the table gets
more or fewer columns and keeps its width. Which rows are header and footer
is known from what is given; where `header` or `footer` is left out, one row
counts as such if the table is marked that way ("Header Row" and "Total
Row" in PowerPoint). For a table with a total that is not marked, or with
several header rows, give `footer` or `header` as well. If any cells are
merged the number of columns has to stay, and if some between header and
footer are, the number of rows has to as well.

### New diagrams

```json
{"slide": 5,
 "diagrams": {"Order": {"replace": {"Pack": "Pack and weigh"}},
              "Roles": "classDiagram\n  Person <|-- Buyer\n  Person <|-- Seller"}}
```

A diagram Kheru drew keeps its source in the file, also when PowerPoint saves
it. `kheru diagrams file.pptx` prints the sources with the number of the slide
and the name of the shape. SmartArt graphics have no source but
[boxes](#boxes-of-smartart-graphics).

- `replace` exchanges texts in the source, old to new and side by side; the
  diagram is then drawn anew. `source`, or just a text, is a whole new one.
- The new diagram takes the place of the old one, and its effects and its
  place among the other shapes. If the old one had its full size and the new
  one would come out smaller, it reaches as far as nothing else stands.
- What was changed on the shapes in PowerPoint, such as places and colours, is
  gone afterwards. If texts were changed, a warning says so.
- With a whole `source`, any group, picture or shape with a place of its own
  can give way to a diagram, also one Kheru did not make.
- `alt` describes it, as for a new diagram.
- Effects that move single parts of the old diagram have to be taken off
  first, with `still` in a change before.

### Boxes of SmartArt graphics

```json
{"slide": 3,
 "diagrams": {"Steps": {"tree": ["Plan", {"name": "Build", "children": ["Walls", "Roof"]}, "Open"],
                        "alt": "Three steps from the plan to the opening"}}}
```

`tree` lists all boxes the graphic has afterwards, in their order: each a
text, or an object with `name`, the boxes below it as `children`, and
`assistant`, which an organisation chart sets beside the line. `kheru
diagrams file.pptx` prints the boxes a file holds in the same form.

- A box whose text was there before stays the same box: colours, pictures and
  places somebody set on it stay, also if it stands elsewhere now. Others are
  new and look as the kind of the graphic has them. Boxes that are not listed
  go.
- To give a box another text and keep all else, use `replace` of the change;
  where the same change has `tree`, it names the box by its new text.
- The kind of the graphic, its colours and its style stay. PowerPoint lays it
  out anew when it opens the file. For other programs, and for `kheru view`,
  the file holds a plain drawing of the boxes until PowerPoint saves it; it
  need not look like what PowerPoint shows.
- Kinds that show only so many boxes do not show more; a warning says so. New
  boxes of a graphic with pictures have an empty place for theirs.
- If the graphic appears box by box, a box that has an effect cannot be taken
  away before `still` took the effects off.
- A graphic takes up to 500 boxes, 30 deep.

### Copies of a slide

```json
{"kheru": 1, "edit": "region.pptx",
 "data": {"regions": [{"name": "North", "sales": [4, 5]}, {"name": "South", "sales": [3, 2]}]},
 "changes": [
  {"type": "each", "in": "regions", "as": "r", "content": [
    {"slide": 2, "copy": true, "fill": true, "with": {"r": "{{r}}"},
     "charts": {"Sales": {"series": [{"values": "{{r.sales}}"}], "alt": "Sales of {{r.name}}"}}}]},
  {"slide": 2, "remove": true}
 ]}
```

This makes one slide per region out of slide 2 and then takes slide 2 away.
`with` hands the entry of the list to the slide, so that `{{r.name}}` in
its text is filled for each copy. Here, and only here, a `{{ ... }}` may
stand for a whole object of the data.

A copy has its own charts, with their sheets, its own diagrams and speaker
notes; pictures and films are shared, so the file hardly grows. Comments
are not copied. Every copy starts from the slide as the file holds it, not
as changes to that slide left it; a `replace` or `fill` without `slide` is
done on copies too. Copies count towards the most slides of a presentation.

The file is not trusted, as a template is not: the same things are refused
and left out, with a warning under `/edit`. Besides, these do not stay as
they were:

- The result is a plain presentation (.pptx), also if the file was one
  with macros or a show.
- The preview picture and the list of slide titles in the properties go;
  they would show the old content.
- Sections follow the slides: a section starts where its first slide now
  stands and runs to the next start.
- A slide that is changed is written anew from what was read: remarks in
  its XML are not kept. A slide nothing changes stays byte for byte.

One request may hold 2000 changes, each naming up to 500 texts and
pictures; a text box takes 500 paragraphs and 500 line breaks. Replacing
may be done at 200 000 places and add up to 16 MB of text in one request.

## Passwords

`kheru render`, `check`, `inspect`, `diagrams` and `view` take `--password-file <file>`, a text file
with the password in its first and only line. `render` encrypts the
presentation with it, and a template or a file to change that is encrypted is
opened with it. The password is not part of the JSON, and not an argument
others could see in a list of running programs.

The form is that of a current Office: AES with 256 bits, the password hashed
100,000 times with SHA-512, and a seal that shows changes. Files of Office
2007 and 2010, which hash with SHA-1, are not opened. A lost password cannot
be recovered. This is done by the crate `office-lock` of Heseb, which programs
that use Kheru as a library call themselves, before or after Kheru.

## Slides as pictures

`kheru render deck.json -o deck.png` writes pictures of the slides instead
of a presentation, and `kheru view deck.pptx -o deck.png` draws a file that
exists, whoever made it. No other program is needed. Several slides become
`deck-1.png`, `deck-2.png` and so on. A picture never replaces a file that
was read, and it is never encrypted, also if the presentation is.

| Option | What it does |
|---|---|
| `--slides 1,3-5` | draws only these slides |
| `--width 1280` | the width of a slide in pixels (16 to 8000, 1600 if not given) |
| `--sheet 4` | puts all slides on one picture, this many in a row |
| `--fonts <dir>` | takes the fonts of this directory instead of those of the computer; `--fonts none` takes none, see below |
| `--password-file <file>` | opens a file that is encrypted |

The pictures are drawn from the finished file, so they show what is in it,
and come close to PowerPoint: the examples were compared with it slide by
slide. They are for looking a deck over, not a replacement for PowerPoint:

- Text is set in the fonts the file names if this computer has them; on a
  Mac also in those PowerPoint brings along. A note tells which one is
  missing. Text in it is set in Liberation Sans, which is part of Kheru and
  as wide as Arial, stretched to about the width of the missing font, so
  that lines mostly end where they would. Characters a font lacks, such as
  Chinese ones, are taken from other fonts; if none has them, they are boxes.
- Arabic is joined, and text from right to left stands in its order.
- Pictures can therefore differ between computers. `--fonts none` sets all
  text in Liberation Sans and gives the same ones everywhere.
- A slide is shown as it is when every effect has played, without movement.
- EMF and WMF are drawn from the calls they hold, also those of GDI+ where a
  file has no others. Ink is drawn from its lines, as wide as the pen was
  pressed. An object of another program shows the picture it brings along.
- Charts are drawn with their legends, tables, trend lines, error bars and
  lines between series, also in space. Where PowerPoint does not say how it
  reckons, such as for the steps of an axis, the size of bubbles or a
  perspective, the pictures were measured; a few steps and places still
  differ by a little.
- Bent text follows all 40 forms PowerPoint has. Artistic effects are in the
  picture a file brings along and are seen as they are there.
- Effects are drawn within three groups that have effects themselves; what
  lies deeper is drawn without.

Where something is not drawn as it would be, a line says so: `note: slide
3: the shape "unheard" is drawn as a rectangle`. Such a note is no warning:
`--strict` does not count it.

A program that uses Kheru as a library calls the crate `kheru-view`. The
crate reads no files by itself: `font_needs` says which fonts a presentation
asks for, and a `FontBook` made of their bytes is used for all that is drawn
within its `with`.

### In LibreOffice

The files open in LibreOffice and look as in PowerPoint, with these
differences, seen in version 26.8:

- A formula is shown as plain text, or as its `alt` if it has one. This is
  so for files PowerPoint saved itself.
- Shadows on the inside, reflections and the softness of some edges are not
  drawn.
- A font that is not installed is replaced by another one. `Consolas`, the
  font of code, comes with Microsoft Office; where it is missing the letters
  of code may not be equally wide.
- In a PDF it writes, the last letter of a small heading in spaced capitals,
  as above a quotation, can be cut off.

### In Keynote

The files open in Keynote without a message and look as in PowerPoint, with
these differences, seen in version 15.4 in the PDFs it writes:

- Lines that carry their names at their ends lose them, and with them what
  tells the lines apart. Say `"legend": "bottom"` if a presentation will be
  shown there.
- A waterfall has no numbers, and its bars are lower. A funnel has the
  numbers that stand on its bars, but not shares and not those beside a bar
  that is too short for them.
- Axes have fewer marks, at distances of Keynote's own choice, and these are
  rounded: the mark between 0 and 15 may say 8 where 7.5 is meant.
- Formulas in cells of a table are missing. All others are there.
- The loudspeaker of a sound is not drawn.
- Glows, soft edges, shadows on the inside and the colour behind marked text
  are missing, and so are the reflection of text and of lines and the shadow
  of a group.
- A picture used as a mark of a list stands closer to the text.

Transitions and animations were looked at in films Keynote made of the slides
(`tools/keynote-movie.sh`):

- Every transition runs. `reveal`, `split`, `bars` and `dissolve` become a
  plain fade, `cut` a short one, and `morph` fades what the two slides do not
  share.
- Every element that comes in comes in, and every one that leaves leaves,
  some in a simpler way: `dissolve`, `wheel`, `checkerboard`, `random_bars`
  and `compress` fade; `box`, `diamond`, `plus` and `wedge` open as a circle;
  `split` wipes; `peek` and `float_in` fly in from the edge of the slide. The
  showy ones move the text as a whole, not letter by letter.
- Lists come point by point, charts series by series and cards one by one.
  Ways of a move are followed.
- Of the effects that stress an element `grow`, `spin`, `pulse`, `teeter`,
  `transparency` and `color_pulse` play, and `wave` and `shimmer` as a short
  growth. Those that change colours or letters, such as `fill_color`,
  `text_color`, `darken`, `bold` and `underline`, do not show. So say nothing
  with them alone if a presentation will be shown there.
- `afterwards` has no effect: the element stays as it is. `flash` stays too,
  instead of vanishing again.

## Accessibility

A presentation is also read aloud, by a program for people who cannot see
it. Kheru writes what such a program needs, and says what is missing.

- **A title on every slide.** A slide without `title` gets the warning "the
  slide has no title", whatever its layout; spaces alone are no title. On
  a layout that has no place for a title (`blank`, or such a layout of a
  template) the title is still written: as a title placeholder above the
  slide, where nobody sees it and a reader finds it first. PowerPoint
  also uses it in the outline and for links to the slide.
- **The order of reading** is the order in the file: the title, then the
  content as written in the JSON (left before right), the `takeaway`, the
  free `elements` in their order, then footer and slide number. (A
  `takeaway` is shown on slides with a body; on `title`, `section`,
  `closing` and `blank` it is not, and that is reported.)
- **Descriptions.** `alt` describes a picture, chart, table or shape, in
  up to 2000 characters; a longer one is cut, and that is reported. A
  picture without `alt` gets a warning; `"alt": ""`, or one of spaces
  only, says that it is decoration and is to be skipped. A shape or text
  box without words and without `alt` is marked as decoration, and so is
  every line; a shape with text needs no description. A chart or a table
  is never decoration: a chart without `alt` is described by its kind and
  the names of its series, a waterfall or a funnel by its categories, a table is read cell by cell.
- **Tables** say which row is the header. A table without `header` gets the
  warning "the table has no header row".
- **Language.** `lang` of the presentation is written on every piece of
  text of the slides and the notes, and `lang` on a span on that span, so
  that the right voice reads it and the spelling check uses the right
  dictionary. A chart names the language once for all its text. Without
  `lang` nothing is said about the language, and the reader takes its own.
- **Contrast.** Text that stands out too little from what is behind it
  gets a warning (4.5 to 1, or 3 to 1 for large text). With a template,
  what its layouts put behind the slides counts too: pictures, gradients,
  bars. Some templates have colours that are weak by themselves; the
  warning is then about the template. Text in tables is checked cell by
  cell. Of a chart the axes, the legend and the title are checked; labels on
  bars and slices get a colour that fits.

Checked in the written file and after PowerPoint saved it again, and with
VoiceOver on a slide open for editing in PowerPoint for Mac: title, picture,
decoration, table, chart and text come in the order of the JSON, with their
descriptions, and the columns of the table are named by its header.

## Problems

Problems name the place in the JSON as a JSON Pointer, say what is wrong
and, where Kheru can tell, how to fix it:

```
error: /slides/0/titel: "titel" is not a property of a slide (did you mean "title"?)
warning: /slides/3/content: the text "Our customers tell us that ..." needs 412 points of height but has 354
```

Errors stop the file from being written. Warnings do not: text that does
not fit, elements that overlap or leave the slide, weak contrast, small
text, pictures without a description, rows with missing cells, Markdown,
words that have no effect. With a
template there is also a warning where something covers a logo or words of
its layouts. A large picture or a band across the slide counts as
background, not as a logo.

Lines that begin with `advice:` say what could be better: a title that only
names a topic, too many points, a chart without a source. Nothing is wrong
with such a file, and `--strict` does not count them. A library caller finds
them in `Output::advice`. See [What makes slides good](GOOD_SLIDES.md).

## Limits

Input is treated as hostile, so everything is limited: the size of the
JSON (16 MB) and the number of values in it, slides (500), elements,
shapes on a slide, the effects a slide plays (1000), paragraphs, comments,
pictures (32 MB each), sounds and films (200 MB each, 240 MB with all pictures), the rows and columns of tables, the values of charts, the size of the file written, and
the time the work may take (60 seconds). Reaching a limit is an error that
names the limit. A library caller can set each one (`Limits`).
