# Security

The input, with its pictures and fonts, is treated as hostile: it may come from
an AI agent that has been taken over.

- Nothing in a document is executed.
- Kheru opens no network connection, and no file a document names unless the
  caller handed it over.
- Size, nesting, the number of slides, elements, paragraphs, pictures and
  chart values, image dimensions and time are limited; so is the size of the
  file that is written. Reaching a limit is an error, not a crash. The time
  is looked at between steps, so it is a limit for runaway work, not a
  promise to the second.
- A template is read as hostile input too. One that would fetch anything
  from outside itself when opened is refused, its macros are left behind,
  and so is everything of its old slides.
- Links lead only to https, http, mailto and tel addresses and to other
  slides.
- The command line program reads the files a document names from one
  directory and nowhere else. Every file below that directory can end up in
  the presentation, so it should hold nothing that must not.
- No `unsafe` code in Kheru's own crates.

Report vulnerabilities privately to the maintainer, not in public issues.
