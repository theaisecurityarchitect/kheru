# Design

Decisions that hold until there is a good reason to change them.

1. **The input is data.** No general programming language. Repetition and
   conditions over supplied data are bounded.
2. **Simple by default, complete on demand.** A few words give a good-looking
   result. Everything can be adjusted.
3. **Good design is the default.** The caller says what a slide is for and what
   it holds; layout, sizes and colours come from the theme. Exact placement is
   possible.
4. **`kheru-ooxml` is shared.** It knows the container, relationships, themes,
   drawings and charts, but nothing of slides, so that Hieratic can use it.
   It comes first.
5. **Real PowerPoint features**: layouts and placeholders, editable charts and
   tables, no slides made of one picture.
   Diagrams follow the same rule: Iteru reads and lays them out, and Kheru
   writes what it drew as shapes, text and attached lines.
6. **Never execute or write macros, and never write anything a program
   fetches by itself when the file is opened.** Hyperlinks a reader has to
   click are fine.
