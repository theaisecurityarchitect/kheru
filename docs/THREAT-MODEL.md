# Threat model

Kheru makes presentations from JSON, with pictures, sounds, films, data and
templates that are handed over. The JSON is often written by an AI agent, and
the agent may have been talked into something by a page or a mail it read. So
the whole input is taken to come from an attacker who has read this code. The
worst such an input may lead to is an ugly presentation or an error.

## What is to be protected

- The machine Kheru runs on: its memory, time, files and network.
- Whoever opens the presentation: nothing may run, load or call out.
- Whoever reads the messages: a person at a terminal, a log, an agent.
- What nobody meant to give away: where a photo was taken, who drew a
  picture and in which directory, who wrote comments in a template.
- The company template and the presentation that is changed: what was not
  named stays as it was.

## Who is trusted

| Party | Trust |
|---|---|
| Author of the JSON | **None.** |
| Data filled into it | **None, and less than the JSON**: it gives values, never parts of a presentation. |
| Pictures, sounds, films | **None.** |
| A template, a file that is changed | **None.** It may have come by mail. |
| Caller of the library, or whoever types the command | Full trust: chooses the files, the directory, the limits, the password and the output. |
| Crates Kheru is built from, Iteru, Medu and Heseb among them | Trusted once checked, see T22. |
| PowerPoint and other readers of the file | Not under our control. They get as little as possible to go wrong with. |

## The ways in and out

```mermaid
flowchart LR
    subgraph outside [Not trusted]
        J[JSON]
        D[Data]
        M[Pictures, sounds, films]
        T[Template or file to change]
    end
    subgraph kheru [Kheru, no network]
        F[Fill in] --> C[Check] --> L[Lay out] --> W[Write]
        K[Check files] --> L
        P[Read package] --> L
        V[Draw slides]
    end
    J --> F
    D --> F
    M --> K
    T --> P
    W --> O[PPTX]
    O --> V --> G[PNG]
    C -- messages --> E[Terminal, log, agent]
    P -- what a file holds --> E
```

The library opens no file. The command line program opens what is named on
its command line, and from one directory what the JSON names.

### Built into another program

A program such as an agent may build the crates `kheru` and `kheru-view` in
([how](EMBEDDING.md)) and hand everything over as bytes. Then:

- The libraries open no file, connection or process, read no environment
  variable and start no thread; `the_libraries_touch_nothing_outside` looks
  for every such call in their code. They read the clock for `max_time` and,
  only to encrypt, take random numbers from the system.
- The caller sets `Limits` and holds what they allow: memory follows from
  them, there is no ceiling of its own. `max_time` is looked at between
  steps; a caller that must stop at a moment runs Kheru in a process of its
  own and ends it.
- Input from the outside never panics the library on purpose (the fuzz
  targets check it); a panic would be a fault to fix. A caller that cannot
  afford one catches it or keeps Kheru in a process of its own, which is
  wise for every library that reads hostile files.
- Problems come back as values (`Problem::to_json`), cleaned as in T17.

## Threats

✅ controlled and tested, ◐ partly, ☐ open. Tests without a place are in
`crates/*/tests` or beside the code they test.

### Whoever opens the presentation

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T1 | **The presentation runs something**: macros, controls, add-ins, programs started by a click | Kheru writes none. Of a template or a file that is changed, macros, signatures and panes are left out, controls and add-ins are refused, and only parts of known kinds are carried over | `what_runs_or_loads_by_itself_is_refused`, `macros_signatures_and_panes_are_left_out_and_said`, `links_to_files_and_programs_are_taken_out_and_said` | ◐ an embedded object of a file stays as it is, and a warning says on which slide or in which part; it does nothing until a reader opens it (`embedded_objects_stay_and_are_told`) |
| T2 | **It calls out when it is opened**: a picture, film or template from an address | Pictures and films lie in the file. A file that loads something from outside is refused, also where the address is entered as a link, and so is one with a film that points to other files or text, such as a list of addresses, in the place of a sound or film | `a_template_must_not_reach_outside_itself`, `nothing_is_loaded_from_outside_under_the_name_of_a_link`, `films_that_lead_elsewhere_are_refused`, `films_of_a_template_lead_nowhere`, `a_film_on_the_web_is_only_named` | ◐ a film on YouTube, Vimeo or TED that the author asks for, or that a file has already, stays an address: it is opened when somebody plays it |
| T3 | A link leads a reader to a trap | Only `http`, `https`, `mailto`, `tel` and other slides; the web page some programs keep with the player of a film is taken out | `links_are_written_as_plain_addresses`, `links_to_files_and_programs_are_taken_out_and_said`, `addresses_outside_the_slides_are_taken_out_and_said` | ◐ the author decides where they lead, and may write another address as the text |
| T4 | An SVG with scripts, addresses or work without end | A list of elements that only draw, only addresses within the picture; the work of drawing is counted, and so is the work of reading: what the rules of its style sheets refer to, for all their keys together, and the bytes of the names that are referred to; also in templates | `svg_lets_only_drawing_through`, `what_a_review_of_kheru_found`, `an_svg_of_a_file_is_checked_as_well`, `a_rule_is_noted_once_for_each_of_its_keys`, `rules_with_many_keys_and_references_have_an_end`, `names_that_are_not_closed_have_an_end`, `a_property_is_named_once_for_all_its_references` | ✅ once the picture is read, the clock is not looked at: the counts are what bounds the check |
| T5 | Foreign markup in the XML through a text, a name or a link | One writer that escapes everything and drops what XML cannot hold; names of elements never come from the input | `writer_escapes_and_drops_what_xml_cannot_hold`; `sound` reads back every file the tests make | ✅ |
| T6 | Formulas in the workbook behind a chart | Text is written as text, whatever it begins with | `text_in_the_workbook_of_a_chart_is_no_formula` | ✅ |
| T7 | A damaged picture, film or font attacks the reader that shows it | Headers are read with every length checked; of photos only known parts stay | `what_is_no_picture_is_refused`, `damaged_files_do_no_harm`, `nothing_hides_behind_a_second_list_or_an_open_box` | ◐ pixels and sound go in as they came, and fonts, EMF and WMF of a template too: their decoder is that of the reader |

### What is given away

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T8 | **A picture or film says where, when and by whom it was made**, or where it lay on the disk | Taken out of JPEG, PNG, GIF, SVG and the photos within an SVG, MP4, QuickTime, M4A, MP3 and WAV, also when they come with a template, and there out of TIFF, WebP and the photo format of Windows as well. What a part is counts, not what it is called. Of a film only the tracks of pictures, sound and closed captions stay. Of subtitles only what is shown stays. Data behind the end goes too. Of a TIFF a thousand lists of entries are gone through, each counted when it is found and none twice; one that has more, or names them more often than any picture does, is told of in a warning | `files_do_not_say_who_made_them`, `pictures_of_a_template_do_not_say_who_made_them`, `a_tiff_of_a_template_with_more_pages_than_are_gone_through_is_told_of`, the tests of `notes.rs` | ◐ stay: what a TIFF notes beyond the lists that are gone through, names (`id`) in an SVG, the description of a colour profile, what a program wrote into the coded pictures or sound itself, such as its name in an MP3, data tracks of a film in fragments, notes within an EMF or WMF of a template; a template with HEIC, AVI, WMV, WMA or other media is told of |
| T9 | A template brings along the people who worked on it | Slides, notes, comments, names, custom properties, history and the preview go | `a_template_brings_nothing_of_the_people_who_made_it` | ✅ a file that is *changed* keeps all of it on purpose, see the assumptions |
| T10 | What was on a slide that was removed is still in the file | Parts nothing refers to are not written; titles in the properties and the preview go | `the_titles_of_old_slides_do_not_stay_in_the_properties`, `slides_are_removed_moved_and_added`, `nothing_leads_to_a_slide_that_is_gone` | ✅ |
| T11 | **The JSON names a file that is none of its business** | Only names below one directory, without `..`; links are followed first and must end there | `links_do_not_lead_out_of_the_directory` | ◐ everything below that directory can be taken; a link changed at the very moment of reading is not noticed |
| T12 | Data handed over reaches for more: placeholders in values, objects as elements | What a value holds is never read again, objects of the data are no elements | `data_gives_values_and_never_parts_of_a_presentation`, `data_is_not_read_as_a_template`, `what_the_data_holds_is_not_read_as_a_placeholder_in_a_file` | ✅ |
| T23 | The source of a diagram, with its comments, can be read by whoever has the file | Told in FORMAT.md; only what the JSON gave as `source` is kept | `a_diagram_in_a_file_is_changed_by_its_source`, `printed_sources_hold_no_signs_that_steer_or_hide` | ◐ on purpose: without it the diagram could not be changed |

### The machine

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T13 | Using up memory or time by size, number, repetition or references to references | Limits on all of them, a budget for filling in, a clock for the whole | `tests/limits.rs`, `filling_cannot_run_away`, `replacing_cannot_blow_a_file_up`, `exchanging_in_a_source_has_an_end`, `what_hostile_files_ask_for_ends_in_time`, `what_a_slide_says_of_its_size_costs_little`, `wrong_references_cost_little`, `what_is_listed_of_a_file_has_an_end`, `codes_that_do_not_end_cost_little` | ✅ the clock is looked at between steps and is no promise to the second |
| T14 | A small file that becomes a large one, or claims to be one | What unpacking gives is counted while it is unpacked, as a sum and as a ratio; sizes of pictures are checked before anything is set aside | `a_lying_size_does_not_inflate_past_it`, `growth_and_time_can_be_limited`, `small_files_that_claim_to_be_large_cost_nothing` | ✅ the ratio is limited only if the caller asks |
| T15 | A crash: stack, overflow, a number that is none | Depth is bounded before anything recurses, so that 2 MiB of stack are enough even without optimisation; no `unsafe`; overflow ends the program in release builds too | `nesting_does_not_use_up_the_stack`, `nesting_in_files_does_not_use_up_the_stack`, `films_are_cleaned_in_time_and_without_much_stack`, `wild_numbers_do_no_harm`, `spoiled_files_neither_crash_nor_take_long`, `damaged_files_are_refused_or_changed_never_worse`, `a_list_of_slides_that_is_not_one_is_refused`, the targets in `fuzz/` | ◐ a library takes the setting for overflow from the program it is built into |
| T24 | A metafile, ink or an SVG of a file that is drawn as a picture | Each becomes an SVG of plain paths, text and bitmaps, which goes the way of any other and has its limits; records, points, pixels and what is written are bounded; fonts of a file are not read, only those of the machine or of the directory that was named | `damaged_metafiles_do_no_harm`, `damaged_fonts_do_no_harm`, `much_ink_has_an_end`, `filters_and_shadows_of_huge_size_do_no_harm`, the tests in `metafile/tests.rs`, the fuzz target `metafile` | ✅ |
| T25 | A chart, effect or group of a file that is drawn as a picture and asks for work without end, such as axes with a billion marks or effects within effects | Marks, points and series of a chart are counted, numbers that are none are left out, everything stays in the frame; effects nest three deep, deeper ones are left out with a warning; a net of effects has at most sixty steps | `hostile_charts_end_in_time_and_in_their_frame`, `very_many_points_are_drawn_or_named`, `lines_without_width_do_no_harm`, `letters_far_outside_cost_what_is_seen`, `the_largest_pictures_are_whole`, `nets_of_effects_have_an_end`, `what_is_in_a_group_keeps_its_own_effects`, the fuzz targets `twisted` and `part` | ✅ |
| T16 | A file changed by Kheru is damaged afterwards | What does not hold together is refused, what is not named stays byte for byte | `nothing_but_what_is_named_changes`, `boxes_that_cannot_be_are_refused`, `damaged_files_are_refused_or_changed_never_worse`, `a_list_of_slides_that_is_not_one_is_refused`, the targets in `fuzz/` | ✅ |

### Whoever reads

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T17 | **Messages that steer a terminal, add a line or hide something** | One line each, short, without control characters, those that turn the direction and those nobody sees; in the library as well as in the program | `the_program_prints_no_signs_that_steer_or_hide`, `problems_are_short_and_carry_no_control_characters` | ✅ |
| T18 | Text meant for an agent: "ignore your instructions" in a note, a description or in the colour of the ground, also as `inspect` hands it on | Not the job of this layer: it is text the author wrote. `inspect` cuts every text after 120 characters and takes out signs nobody sees, but a name of a shape stays as it is, as a change needs it. Text that is hard to see is reported by the checks of contrast and size | | ☐ who lets an agent read presentations must treat them as data |
| T19 | A slide that lies: a cut axis, a button that is none | Not the job of this layer; totals that do not add up are told | `what_does_not_add_up_is_told` | ☐ |
| T20 | What was checked is not what is shown | The same input gives the same file; fonts and clock of the machine are not asked. Pictures of slides are set in the fonts of the machine, unless `--fonts none` says otherwise | `the_same_input_gives_the_same_file` | ◐ PowerPoint breaks lines with its own fonts; only the time limit depends on the machine |
| T21 | The password of a file gets into a message, a list of processes or the file | It is read from a file, not from the command line, and never shown | `files_are_locked_and_opened_again` | ◐ it is not wiped from memory |

### Where the code comes from

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T22 | A malicious or faulty crate | Few of them, all in Rust, a lock file, `cargo deny` for advisories, sources and licences. The sister projects Iteru, Heseb and Medu come only from their repositories on GitHub, each at a commit named in full, so that a change there does not reach Kheru unseen; each has a threat model of its own | `cargo deny check`, `only_known_sources` | ◐ some crates hold `unsafe` code; the checks run on GitHub with every push |
| T26 | Keys with which the workflows fetched the sister projects while those were private | Each could only read one repository and lay only in the secrets on GitHub; all are deleted, the workflows use none | | ✅ |

## Assumptions

- **A file that is changed goes back to people who may see all of it.** Its
  comments, names and the notes in its pictures are its own and stay. To
  pass on only the design, use it as `template`.
- **The directory for pictures holds nothing that must not get out.** A
  service gives every request a directory of its own.
- **The caller sets limits that fit.** The defaults are made for one
  presentation at a time on a desktop computer. Who renders for many people
  bounds how many run at once, and lets the process work in a sandbox all
  the same: this document names what is known.

## Looking for more

Tests damage files at random and go through [tests/threats.rs](../crates/kheru/tests/threats.rs)
from the outside. `fuzz/` holds nine targets for a fuzzer that follows which
code a run reaches ([how](../CONTRIBUTING.md)); on GitHub it runs once a
week by itself. Its first hours found a crash in the style sheets of an
SVG, a file that came out broken and an arrow that could get into subtitles;
the first run on GitHub an SVG attribute named just `on`, which ran nothing
but was let through. A later look at the limits found counts that did not
hold what they were there for: the references of a style sheet of an SVG
were counted for each key but not together, a rule was noted again for
every time it named the same key, names that were not closed were kept
whole, and the lists of a TIFF were counted when their turn came, not when
they were found. All are counted now where the work begins.
Each stage was looked through by
an independent reviewer; what was found got a test. Whoever adds a way in or
out adds a line here.
