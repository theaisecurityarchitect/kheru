# Roadmap

The goal: everything a professional PowerPoint presentation can hold, written
from JSON, well designed without help from a person.
An item is ticked when it works, is tested and is documented.

## 1. Foundation
- [ ] JSON format with a version, a JSON Schema generated from the Rust types, and errors with the path, the reason and a suggestion
- [ ] Library API and command line program: `render`, `check`, `schema`
- [ ] Limits for input size, depth, counts, pictures and time; hostile input tests and fuzzing
- [ ] The same input gives the same bytes
- [ ] Files open without a repair message in PowerPoint, LibreOffice and Keynote
- [ ] Crate `kheru-ooxml`, shared with Hieratic: ZIP container, relationships, content types, themes, drawings, charts

## 2. Design
- [ ] Themes with colours, fonts and effects; masters and layouts as real PowerPoint layouts
- [ ] A layout for every common purpose: title, section, text, two columns, picture, comparison, quote, numbers, timeline, table, chart, team, closing
- [ ] Placement by layout, by grid or exact
- [ ] Text is measured: overflow is reported or the size adapted, elements do not overlap unnoticed
- [ ] Contrast and smallest text size are checked

## 3. Content
- [ ] Text with levels, lists, links, columns, all character formats, right-to-left text
- [ ] Pictures: cropping, masks, transparency, alternative text; SVG with a fallback
- [ ] Shapes of all presets, own curves, lines, connectors that stay attached, groups, gradients, shadows
- [ ] Tables with styles and merged cells
- [ ] Charts that can be edited, with their data embedded: all common kinds
- [ ] Diagrams from Iteru as editable shapes
- [ ] Formulas, icons, code with highlighting
- [ ] Sound and video handed over by the caller

## 4. Presenting
- [ ] Speaker notes, slide numbers, date, footer, sections
- [ ] Transitions; animations: appear, emphasis, leave, paths, order and timing
- [ ] Links between slides, comments, hidden slides, slide sizes

## 5. Templates and existing files
- [ ] Start from a given PPTX or POTX and use its layouts, colours and fonts
- [ ] Fill placeholders, repeat slides over supplied data, within limits
- [ ] Change an existing PPTX by JSON instructions and leave everything else in it untouched
- [ ] Good own templates: pitch, report, project status, training, company introduction

## 6. Quality
- [ ] Accessibility: titles, reading order, alternative text, language
- [ ] Slides as pictures, to check them without PowerPoint
- [ ] Encryption with a password
