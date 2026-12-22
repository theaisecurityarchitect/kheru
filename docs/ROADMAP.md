# Roadmap

The goal: everything a professional PowerPoint presentation can hold, written
from JSON, well designed without help from a person.
An item is ticked when it works, is tested and is documented. Notes in
brackets say how far an open item is.

## 1. Foundation
- [x] JSON format with a version, a JSON Schema generated from the Rust types, and errors with the path, the reason and a suggestion
- [x] Library API and command line program: `render`, `check`, `schema`
- [x] Limits for input size, depth, counts, pictures and time; hostile input tests and fuzzing
      (done: limits for size, depth, counts, pictures, charts, the written file and time, each with a test that reaches it; tests that damage the examples and a template at random; two independent reviews, the second of reading and changing foreign files, whose findings are fixed and tested (`tests/foreign.rs`); a threat model with a test for each control (`THREAT-MODEL.md`, `tests/threats.rs`); nine targets for a fuzzer with coverage feedback for all that is read, `fuzz/`, run for half an hour to an hour on files from elsewhere and shorter on the rest, with three findings fixed and tested; on GitHub every target runs ten minutes once a week by itself, whose first run found a fourth)
- [x] The same input gives the same bytes
- [x] Help for models that write the JSON: the schema and an example of one part, messages that name what there is
- [ ] Tried with a small model
      (done: nine tasks in plain words with checks of what the slides say, two ways to solve each and many ways to fail, `evals/`. Open: letting a model do them)
- [x] Files open without a repair message in PowerPoint, LibreOffice and Keynote
      (the examples and templates in PowerPoint for Mac, `tools/powerpoint.sh`, in LibreOffice 26.8, `tools/libreoffice.sh`, and in Keynote 15.4, `tools/keynote.sh`, each looked at as pictures; what looks different is listed in FORMAT.md for [LibreOffice](FORMAT.md#in-libreoffice) and [Keynote](FORMAT.md#in-keynote). These programs are started by hand, not by the tests. Transitions and animations were looked at in films Keynote made, `tools/keynote-movie.sh`)
- [x] Crate `kheru-ooxml`, shared with Hieratic: ZIP container, relationships, content types, themes, drawings, charts

## 2. Design
- [x] Themes with colours, fonts and effects; masters and layouts as real PowerPoint layouts
      (six themes, a master and thirteen layouts with placeholders; the shadow of the theme, which cards and elements refer to; shadows, also inner ones, glows and soft edges on elements, looked at in PowerPoint with `examples/effects.json`. The same and reflections on lines, groups and tables, as PowerPoint draws them. Bevels, depth and turning in space, and effects on charts: see part 7)
- [x] A layout for every common purpose: title, section, text, two columns, picture, comparison, quote, numbers, timeline, table, chart, team, statement, closing
- [x] Placement by layout, by grid or exact
      (tested in `tests/placement.rs`, described in `docs/FORMAT.md`)
- [x] Text is measured: overflow is reported or the size adapted, elements do not overlap unnoticed
      (in a shape the room it leaves counts: a triangle has room only in its middle. Measured in PowerPoint for every preset with `tools/text-rooms.sh`, at three sizes; a test compares)
- [x] Contrast and smallest text size are checked
- [x] Slides that are good, not only correct
      (what studies and practice say is collected with sources in `docs/GOOD_SLIDES.md`; content grows into free room, names stand at the lines, `highlight` greys what is beside the point, `source`, the layout `statement`; `advice` says what could be better. The examples `pitch`, `project-status` and `business-figures` and the templates follow it, looked at in PowerPoint; the other examples show what is possible and not how to tell a story. Whether a chart proves its title is checked as far as that can be worked out, see part 7)

## 3. Content
- [x] Text with levels, lists, links, columns, all character formats, right-to-left text
      (looked at in PowerPoint: Arabic and Hebrew, every character format, numbered lists, three columns)
- [x] Pictures: cropping, masks, transparency, alternative text; SVG with a fallback
      (PNG, JPEG, GIF and BMP with fit, masks, transparency, shadow, caption and alternative text; SVG, checked so that it only draws, also as a background and in a file that is changed, looked at in PowerPoint with and without a bitmap beside it. The bitmap is drawn from the SVG by Kheru itself and was compared with WebKit: shapes, style sheets, gradients, patterns, cuts, masks, markers, text, also along a line, pictures within and the common filters. What PowerPoint leaves out of an SVG is told.)
- [x] Pictures behind slides, and dark slides among light ones
      (`background_picture` with a veil that is strong where the text stands, contrast measured on the picture; `tone` turns the colours of the theme around, also in a template. `examples/photos.json` looked at in PowerPoint and saved again by it. A photo that is stored on its side is turned, with an encoder of Kheru's own; looked at in PowerPoint as a background, in a placeholder and in a circle)
- [x] Shapes of all presets, own curves, lines, connectors that stay attached, groups, gradients, shadows
      (all 187 presets by name; curves from SVG paths or steps, polygons; lines attached to elements by name, straight, with corners or curved; groups, also nested. Looked at in PowerPoint with `examples/drawings.json`; that lines follow was tried by moving shapes in PowerPoint by script. Where PowerPoint attaches lines to each preset was measured in PowerPoint, not assumed. The handles that change a preset, with their usual values read out of PowerPoint; mirroring; groups turned and mirrored as a whole, all looked at in PowerPoint.)
- [x] Tables with styles and merged cells
- [x] Charts that can be edited, with their data embedded: all common kinds
      (waterfalls and funnels are made of stacked bars, so every program shows them; looked at in PowerPoint, and Excel recalculated their workbooks to the same values, also after a number was changed. Histograms and box plots are made in the same way, of columns and of bars with error bars; looked at in PowerPoint and LibreOffice.)
- [x] Diagrams from Iteru as editable shapes
      (every kind of diagram Iteru draws, in the colours and the font of the theme; text inside its shape, lines attached to both nodes where a connector takes nearly the same way. Looked at in PowerPoint with Iteru's own examples of all kinds.)
- [x] Code with highlighting, line numbers and marked lines
      (19 families of languages, with the reader of Medu; numbers are counted by PowerPoint, so a copy does not hold them. Looked at in PowerPoint in light and dark themes)
- [x] Formulas that can be edited in PowerPoint
      (the LaTeX notation of Medu, in lines of text, titles, tables and as elements. Looked at in PowerPoint for Mac with about sixty formulas, which PowerPoint also saved again; `examples/technical.json`. The room a formula takes is an estimate, as PowerPoint draws it. Formulas are numbered, and texts refer to them by name. LibreOffice shows the text that stands in for a formula, and Keynote the formula, but not in cells of a table)
- [x] Icons
      (181 of Kheru's own, drawn for it, under 451 names; as elements, on cards, figures, steps of a timeline, status lines and people; each one shape that can be recoloured; as marks of lists, which PowerPoint wants as pictures; icons of the author's own by a name. All looked at in PowerPoint; `examples/icons.json`.)
- [x] Sound and video handed over by the caller
      (MP4, MOV, MP3, M4A, WAV; start by a click on it, by the next click, with or after an effect; parts of a file, fading, loop, volume, full screen, sound over several slides. PowerPoint writes the timelines back unchanged, and a film it exported plays the chosen part by itself. Subtitles in several languages, from WebVTT or SubRip, which PowerPoint for Mac took over and wrote back as its own, and shows them while a film plays. `examples/media.json`)

## 4. Presenting
- [x] Speaker notes, slide numbers, date, footer, sections
- [x] Transitions; animations: appear, emphasis, leave, paths, order and timing
      (17 transitions with side, length and moving on by itself, also one for the whole presentation; 71 effects on any element, group, line, table or chart: start by click, with or after, delay, length, repeat, back and forth, order; text paragraph by paragraph, cards, figures and steps one after the other; charts by series, by category or point by point; text by word or letter; what is over hidden or dimmed; effects started by a click on an element; `build` for a whole slide. How each one is written was read from files PowerPoint wrote, not assumed. Checked with `examples/motion.json` and `tools/effects.sh`: PowerPoint names every transition and effect as meant and writes the timelines back unchanged. The 48 newer effects, the steps of charts, words and letters and what comes afterwards were also looked at in a film PowerPoint made of them, `tools/movie.sh`. Not tried by hand: the click on an element while presenting; PowerPoint keeps it as written and leaves the element hidden until then.)
- [x] Links between slides, comments, hidden slides, slide sizes
      (links, hidden slides; the sizes 16:9, 4:3, 16:10, A4, letter and free ones, tested and looked at in PowerPoint, with layouts made for landscape. Comments with authors, dates and answers, also added to a file: PowerPoint for Mac reads them and writes them back whole. Comments in the form PowerPoint writes since 2021 are added where a file has such, and where one is marked as settled; PowerPoint for Mac wrote them back whole)

## 5. Templates and existing files
- [x] Start from a given PPTX or POTX and use its layouts, colours and fonts
      (checked by hand with three templates made by PowerPoint for Mac, as .pptx and .potx. A template may have several masters, each slide chooses; looked at in PowerPoint. The checks draw each layout that is used and know its pictures, gradients, bars, logos and words, and layouts that turn light and dark around; tried with all 52 designs (.thmx) PowerPoint for Mac brings, a deck of six slides each, and the findings looked at in the drawn slides. Content keeps clear of a title that is not at the top. Text in tables and charts is checked against what is behind it as well. The variants of a design can be chosen)
- [x] Fill placeholders, repeat slides over supplied data, within limits
      (`data`, `let`, `each`, `if`, components, formats by language, data from outside with `--data`; in a file that is changed, `fill` fills placeholders in the text of its slides. Looked at in PowerPoint with `examples/regions.json`. A slide of an existing file is repeated with `copy`, each with its own charts and notes)
- [x] Change an existing PPTX by JSON instructions and leave everything else in it untouched
      (text, pictures, notes, the data of charts, rows and columns of tables, hiding, removing, moving, copying and adding slides; checked by hand with files saved by PowerPoint for Mac. The transition of its slides can be changed their effects taken off and new ones given to what is on them, which PowerPoint read and wrote back as meant, and texts in diagrams replaced and filled. Boxes of SmartArt graphics are added and taken away. `inspect` lists the slides and shapes of a file by the names the changes take)
- [x] Good own templates: pitch, report, project status, training, company introduction
      (`templates/`, each with example data, optional parts, and fixed words and language that the data can set; looked at in PowerPoint)

## 6. Quality
- [x] Accessibility: titles, reading order, alternative text, language
      (a title on every slide, unseen where the layout shows none; warnings for a missing title, picture description or table header; text-less shapes marked as decoration; the language on every piece of text of slides and notes, and once in every chart. An independent review found thirteen things, which are fixed and tested. Checked in the file and after PowerPoint saved it again. VoiceOver was tried with it, see part 7)
- [x] Slides as pictures, to check them without PowerPoint
      (crate `kheru-view`: draws the finished file, also of other programs: text, shapes, pictures, tables, charts, diagrams, formulas, shadows; single slides or all on one sheet. All twelve examples compared with PowerPoint slide by slide. What cannot be drawn is said. All preset shapes, with their handles and shades, were laid beside PowerPoint's, and the room for text in each was measured there. Backgrounds of the theme, pictures in changed colours or laid side by side, and shapes that show the background were compared with twelve designs of PowerPoint.)
- [x] Encryption with a password
      (AES-256 as a current Office writes it, with the crate `office-lock` of Heseb; a template or a file to change that is encrypted is opened with it. PowerPoint for Mac asked for the password and opened the file)

## 7. What was left for later
Everything the notes above call "not yet", as a list to work off. Kheru is not
finished before it is done; what turns out to be impossible is said here with
the reason.
- [x] Bevels, depth, materials, light and turning in space (`three_d`)
      (twelve edges, ten materials, fifteen lights, nine views and free turns with perspective, on elements, groups and letters; looked at in PowerPoint. What light and material make of a colour was measured there, so that the contrast of a text is checked against what is seen)
- [x] Shadows, glows, soft edges and bevels on charts
      (for all of a chart or for a series; every kind looked at in PowerPoint)
- [x] Sunburst and treemap as charts of PowerPoint, and the other kinds of PowerPoint 2016; changing their data in a file
      (sunburst and treemap are written as PowerPoint's own, with a drawing beside them for programs that do not know them; waterfall, funnel, histogram, box plot and pareto are made of older charts, so that every program shows them. In a file the data of all of them can be changed, also of those PowerPoint made. Looked at in PowerPoint, before and after it saved the file itself, in a group and on dark slides. Not possible: maps of regions, as PowerPoint fetches their outlines from the web, and Kheru makes nothing that needs the network)
- [x] Sounds with transitions and effects
      (WAV, once or until the next sound, or an end to it; also in a file that is changed, where a sound nothing plays any more is taken out. PowerPoint opens it and writes every sound back)
- [x] The rarer effects of PowerPoint and its ready-made ways of a move
      (59 effects and 64 ways. PowerPoint was asked to put each on a slide; what Kheru writes is the same, step by step, but for the slant of a text, which leaves bold as it is. PowerPoint names all of them; those that are put together otherwise were looked at in a film)
- [x] Bookmarks in films, effects started by them, and films on the web as a link
      (also `play`, `pause` and `stop` as effects, and all of it in a file that is changed; PowerPoint opens it and writes it back. Films from YouTube, Vimeo and TED, only named and never opened)
- [x] Icons in a line of text
      (PowerPoint has nothing for that: it aligns a picture that fills a letter to the line, not to the letter. So the line keeps a gap and the icon is laid over it; it comes and goes with its paragraph. Looked at in PowerPoint, Keynote and LibreOffice: in titles, lists, cells, columns, turned shapes, beside larger letters and in justified lines. Other fonts than Arial are measured less exactly, which is told)
- [x] A group scaled as a whole; lines that stay at a point a handle moves; the inside of an outline that crosses itself
      (groups take `x`, `y`, `width`, `height`, and text and lines grow with them. Where each preset has its points was measured in PowerPoint with eight sizes and places of the handles, `tools/connection-points.sh`; 24 of the points of round arrows, arcs, a gear and a few more follow no rule that was found, and lines to them are drawn without being attached, with a warning. `fill_rule` as in SVG, though PowerPoint only knows one of the two rules. All looked at in PowerPoint)
- [x] Attached lines for class and entity relationship diagrams; a diagram in a file changed by its source
      (the ends PowerPoint does not have lie with the box and move with it, and boxes have a point where each line ends. Boxes were moved in PowerPoint by script, and lines and ends went along. The source is kept as a tag of the group, which PowerPoint wrote back unchanged; `kheru diagrams` prints it. Looked at in PowerPoint before and after)
- [x] Boxes of diagrams (SmartArt) added and taken away
      (`tree` lists the boxes as they are to be; looked at in PowerPoint with a list, a process, a tree and columns of layouts written for the test: new, gone and moved boxes, and a box coloured by hand that keeps its colour. Not tried with the layouts PowerPoint brings, which no file at hand holds)
- [x] The variants of a design saved as .thmx
      (`variant` by number, `size` for the one for 4:3 slides; tried with all variants of the 52 designs PowerPoint for Mac brings, those of four looked at in PowerPoint)
- [x] Whether a chart proves its title
      (what can be worked out: direction, percentages, multiples, the largest and the smallest, in four languages, as advice. Not possible without understanding language: everything else a title can say)
- [x] Slides as pictures: 3-D
      (edges, depth, all 43 views, perspective, materials and lights, worked out from balls and blocks PowerPoint drew, and laid beside its slides)
- [x] Slides as pictures: other fonts, joined Arabic
      (the fonts of the computer or of a directory, ten families in normal, bold and italic, Arabic, Hebrew, Chinese, Japanese, Korean, Thai and Hindi compared with PowerPoint; `--fonts none` gives the same pictures on every computer)
- [x] Slides as pictures: EMF and WMF, ink
      (own readers, also for GDI+; files of Office and LibreOffice and three that use every call, laid beside PowerPoint, which leaves out turned text, masks and some pictures there; ink measured in PowerPoint: frame, pressure, marker)
- [x] Slides as pictures: what notes still named
      (bent text in all forms, letters with gradients, pictures, outlines and effects, patterns, double lines, the 74 table styles PowerPoint only names, changed colours of pictures, reflections and shadows that lean, effects within groups with effects; charts with tables, trend lines, error bars, lines and bars between series, second pies, and all kinds in space. An independent review found twenty-four more things, which are fixed and tested, among them axes of time, names of several levels, tables read from the right, upright text in cells, blur and laid-over colours. About sixty slides made for it were laid beside PowerPoint's, `tests/views.rs`. Effects that work on each other (`effectDag`) are worked out step by step, as PowerPoint does; what it makes of each step was looked at there. Known to differ a little: very strong perspectives, the shine of bubbles in space, two glows around each other, the mirror image of a body in space within a group)
- [x] SVG: filters with noise, light and distortion, and the four ways of mixing whole colours
      (also tiles, weights around a point and pictures in a filter; every step and every way laid beside the picture macOS draws)
- [x] Looked at: animations in Keynote, formulas in other programs
      (17 transitions and 93 effects in films Keynote made; what is simpler or missing there is listed in FORMAT.md for [Keynote](FORMAT.md#in-keynote) and [LibreOffice](FORMAT.md#in-libreoffice))
- [x] Looked at: the mark of a comment, subtitles while a film plays, a click on an element while presenting
      (in PowerPoint for Mac: both languages of the subtitles stand in the menu of the film and are shown in time; they are off until somebody picks one. A click on the element starts its effect, a click beside it goes on)
- [x] Looked at: a screen reader
      (VoiceOver with PowerPoint for Mac, one slide, while editing. The title, a shape marked as decoration, the cells of a table and the text of a shape were read in the words VoiceOver shows. The picture, the chart and the header of the table were checked in what PowerPoint hands to the screen reader: each with its description, the columns named by their headers, all in the order of the JSON. Not tried: a running presentation, other screen readers)
- [x] Fuzzing that runs by itself
      (`.github/workflows/fuzz.yml`, every target ten minutes once a week on GitHub, with what was learned kept for the next time; `test.yml` runs the tests, clippy and `cargo deny` on every push. The first run found an SVG attribute named just `on`, which is now refused as well)
