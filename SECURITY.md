# Security

The input, with its pictures and fonts, is treated as hostile: it may come from
an AI agent that has been taken over. [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md)
goes through the threats one by one, with the test for each and what is open.

- Nothing in a document is executed.
- Kheru opens no network connection, and no file a document names unless the
  caller handed it over.
- Sounds and films are not decoded. Their headers are read with every length
  checked, and films that point to other files are refused.
- Notes of cameras and programs are taken out of pictures (JPEG, PNG, GIF,
  SVG and the photos within it), films (MP4, QuickTime) and sounds (M4A, MP3,
  WAV) that are handed over or come with a template: where and when they were
  taken, with what, by whom, in which directory they lay, previews, and what
  follows the picture. In a template TIFF, WebP and the photo format of
  Windows are cleaned as well; a TIFF with more lists of entries than are
  gone through is named in a warning. Of a film the times and the names of
  programs are emptied, and only the tracks with pictures, sound and closed captions
  stay: the way a camera went, the time of day, titles and subtitles go.
  Of files of subtitles the comments, names and style sheets go.
  What is seen does not change; how a photo is to be turned is still said.
  Not looked for: names of parts (`id`) of an SVG, the description of a
  colour profile, what a program wrote into the coded pictures or sound
  itself, such as its name in an MP3, data tracks of a film that is cut into
  fragments, EMF and WMF of a template, and what a file that is changed
  already has. HEIC, AVI, WMV, WMA and other media of a template stay as they
  are, with a warning.
- Messages are shown on one line, without signs that steer a terminal, turn
  the direction of writing around or cannot be seen.
- Size, nesting, the number of slides, elements, paragraphs, pictures and
  chart values, image dimensions and time are limited; so is the size of the
  file that is written. Reaching a limit is an error, not a crash. The time
  is looked at between steps, so it is a limit for runaway work, not a
  promise to the second.
- A template, and a file that is changed, are read as hostile input too:
  - Only parts of kinds that are known to be plain content are carried
    over: slides, masters, layouts, themes, pictures, media, charts with
    their workbooks, diagrams, fonts, comments, properties and embedded
    objects. A file with a control or an add-in that runs when the file is
    opened, or with a part of an unknown kind, is refused. An embedded
    object stays as it is: it does nothing until a reader opens it.
  - A file that loads a picture or anything else from an address outside
    itself is refused, also where the address is entered as if it were a
    link.
  - So is a file with a film that points to other files, or may do so in a
    place that cannot be read, and one with text, such as a list of
    addresses, in the place of a sound or a film.
  - An SVG in such a file is checked as closely as one that is handed over.
    If it holds more than a drawing it is left out, and the bitmap beside it
    is shown; without one the file is refused.
  - Macros, signatures, changes to the ribbon and panes of add-ins are left
    out, and that is reported.
  - A file that does not hold together (a part that is missing, a list of
    slides that names something else, markup that is not well-formed) is
    refused rather than repaired.
  - Of a template, the slides go with their notes and comments, and so do
    the names of the people who commented, the history of changes, custom
    properties, the preview picture and links from the master to slides. A
    file that is changed keeps what the changes do not name; the titles of
    its old slides in the properties and the preview picture go.
  - What the changes may add is counted for one request: the text that
    replacing adds, the places at which text is replaced, and the
    formatting copied for new text, the bytes and parts of copied slides and
    charts with what they refer to, the points, series and names of charts,
    the rows and columns of tables.
    One slide is held in memory at a time.
- An SVG may only draw. Elements and addresses are let through by a list;
  scripts, links, animations and everything outside the picture are refused,
  and so is a picture that would keep a program drawing for very long. Kheru
  draws it itself only after that check, with limits for the time (10 s for the
  bitmap in a presentation; in a preview the time of the whole preview), the
  depth, the sheets held at a time, the pixels of pictures within and the
  steps of filters.
- Data that is filled into a document gives values, never parts of a
  presentation: what it contains is not read as a placeholder, not in a new
  presentation and not in a file that is changed; in a text it is text; and
  an object of the data cannot be put into the document, except as a value
  that the text of a copied or changed slide is filled with (`with`), where
  it is data as before. Filling has a
  budget of work that every repetition, condition and calculation counts
  against, and the filled document is limited in values and bytes. A
  document that is itself not trusted can still name any file handed over
  and write any text, with or without data.
- Links lead only to https, http, mailto and tel addresses and to other
  slides. In a template or a file that is changed, other links (to files,
  to programs, to other presentations) are taken out, and that is reported.
- The command line program reads the files a document names from one
  directory and nowhere else. Every file below that directory can end up in
  the presentation, so it should hold nothing that must not.
- Slides are drawn as pictures from the file alone. Nothing is loaded from
  outside it and nothing is executed. The width and the pixels of a picture,
  the shapes of a slide, the pixels of pictures in the file, their nesting,
  the characters of a text and the time are limited, and the time is also
  looked at within a shape, a text and a chart; the layouts of a
  template are drawn in the same way to check a deck, for 15 seconds and
  with 64 MB kept at most, and it is said if that was not enough; numbers that make no
  sense are cut to a range or left out. Tests draw files with values
  damaged at random.
- No `unsafe` code in Kheru's own crates.

What could go wrong, what is done about it and what is still open is in the
[threat model](docs/THREAT-MODEL.md), which is part of every release.

## Reporting a vulnerability

Please tell us privately, not in a public issue: on GitHub, open
**Security** and choose **Report a vulnerability**. Say which input shows it
(the JSON, and the picture, template or file it needs) and what happens.
Anything counts: a presentation that runs, loads or calls out to something
when it is opened, something of the input that gets out where it should
not, a crash, a hang, too much memory, a limit that does not hold. The fix
comes with a test that uses that input, and the threat model is brought up
to date.
