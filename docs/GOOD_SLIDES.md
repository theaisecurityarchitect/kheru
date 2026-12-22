# What makes slides good

Kheru can tell whether a slide is broken. This page is about whether it is
good. It collects what studies have measured and what people who make many
presentations recommend, and says how Kheru helps with it. The two are kept
apart on purpose: much of what is said about slides is custom, not knowledge.

The short version, for a person or a program that writes the JSON:

1. Write the titles first, as sentences. Read one after the other they tell
   the whole story.
2. One slide, one message. Show the evidence for it: a chart, a picture, a
   diagram, a few large figures. Not a list of keywords.
3. Colour what the title talks about, and leave the rest grey.
4. Put what you say into `notes`, not on the slide.
5. Say where figures come from: `source`.
6. Begin with the result, end with what the audience should do.

## What has been measured

- **A sentence as the title and a picture as its evidence** work better than
  a topic as the title and a list below it: listeners understood more and
  remembered more ([Garner and Alley 2013][alley-2013],
  [Garner and others 2011][alley-2011], [the group's own summary][alley-web]).
  These were small studies with students of engineering, made by the people
  who teach the method.
- **Learning from words and pictures** ([overview of Mayer's work][mayer]):
  - what is interesting but beside the point does harm;
  - showing where to look helps: emphasis, arrows, order;
  - words belong next to what they describe. This effect is among the
    strongest, found in all nine of nine comparisons. A name at the end of a
    line beats a legend below the chart;
  - words and the picture they belong to should come at the same time;
  - that reading the spoken text along does harm is found only weakly.

## What experienced people recommend

This is opinion and custom, from firms that sell advice or tools as well.
They agree with each other to a high degree.

| Topic | Custom | Sources |
|---|---|---|
| Title | a full sentence with the result, at most 15 words and two lines, always in the same place | [1][ocor-std] [2][slideworks-title] |
| Story | summary first, then sections, then next steps; details in an appendix | [3][slideworks-mck] [4][ocor-quality] |
| Text size | titles from 28 points; text from 16, at the very least 12 in decks to be read; large halls from 28; up to three sizes on a slide | [5][brightcarbon] |
| Too much text | cut it or split the slide rather than making it smaller | [6][swd] [7][typography] |
| Charts | grey first, then colour for what matters; write names at the lines; the title says what is to be seen; with more than seven colours it is the wrong chart | [8][dw-emphasis] [9][dw-text] [10][dw-colors] |
| Origin | a line with the source under every chart and table | [1][ocor-std] |
| For everyone | a title of its own on every slide, descriptions of pictures, text from 18 points, colour never the only sign | [11][ms-a11y] |

## What Kheru does by itself

- Titles stand in the same place on every slide and take two lines.
- Cards, figures, timelines, portraits, tables, diagrams and traffic lights
  become larger while there is room, up to half as large again.
- One or two figures are shown very large.
- Two to five lines whose ends keep apart carry their names there instead of
  a legend.
- Bars that show their values have no axis and no grid lines.
- `highlight` in a chart colours what is named and greys the rest.
- The layout `statement` gives one sentence a slide of its own.
- A photo behind a slide gets a veil where the text stands, and the contrast
  is measured on the picture itself.
- `source` writes the origin of the figures small below the content.

## Advice

`render` and `check` print lines that begin with `advice:`. They are no
warnings: nothing is wrong with the file, and `--strict` does not count
them. Advice is given when

- a title names a topic in up to three words, or is longer than 15 words. A
  short sentence such as "Der Umsatz wächst" is no topic;
- two slides have the same title, or the `takeaway` repeats it;
- a list has more than six points, or a slide more than 90 words;
- three slides in a row show nothing but text;
- a pie has more than six slices, a chart more than five series without a
  `highlight`, a table more than twelve rows;
- the title says something about the only chart of the slide that its numbers
  contradict: that it grows or falls, by how many percent, that it doubled,
  or which part is the largest;
- there are charts or tables, and no slide names a `source`;
- more than 15 slides have no section among them.

The numbers are the custom described above, rounded so that the advice is
rather too rare than too frequent. There are good reasons to do otherwise: an
agenda is called "Agenda". At most 40 pieces are given.

Kheru counts words, works numbers out and looks at kinds of elements. It does
not understand sentences. Whether a short title is one it tells by common
verbs, and in German also by a word in small letters at its end. For a title it finds words such as "grows" or
"größte" in English, German, French and Spanish, and stays silent where
anything is in doubt: at a "not", a "but", a question, or where a percentage
could come from any two numbers of the chart. So silence does not mean that a
title is true, and whether the story holds it cannot see.

[alley-2013]: https://www.ijee.ie/articles/Vol29-6/23_ijee2791ns.pdf
[alley-2011]: https://peer.asee.org/17510
[alley-web]: https://writing.engr.psu.edu/research.html
[mayer]: https://www.unh.edu/teaching-learning-resource-hub/sites/default/files/media/2023-06/itow-research-based-principles-for-designing-multimedia-instruction-mayer.pdf
[ocor-std]: https://ocor.ai/blog/consulting-slide-standards
[ocor-quality]: https://ocor.ai/blog/consulting-quality-slides
[slideworks-title]: https://slideworks.io/resources/how-to-write-action-titles-like-mckinsey
[slideworks-mck]: https://slideworks.io/resources/how-mckinsey-consultants-make-presentations
[brightcarbon]: https://www.brightcarbon.com/blog/presentation-font-size
[swd]: https://www.storytellingwithdata.com/blog/how-many-words-is-too-many
[typography]: https://practicaltypography.com/presentations.html
[dw-emphasis]: https://www.datawrapper.de/blog/emphasize-with-color-in-data-visualizations/
[dw-text]: https://www.datawrapper.de/blog/text-in-data-visualizations/
[dw-colors]: https://www.datawrapper.de/blog/colors/
[ms-a11y]: https://support.microsoft.com/en-us/office/make-your-powerpoint-presentations-accessible-to-people-with-disabilities-6f7772b2-2f33-4bd2-8ca7-dae3b2b3ef25
