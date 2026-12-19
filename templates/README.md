# Templates

Five presentations that are written once and filled with your data. Each
file is an ordinary Kheru document with example data inside, so it renders
as it is:

```sh
kheru render templates/pitch.json -o pitch.pptx
kheru render templates/pitch.json --data my-company.json -o pitch.pptx
```

The data handed over is laid over the example data name by name: give the
names you want to change. A part marked "optional" is left out, with its
slide, when its name is set to `null`. `kheru expand` prints the filled
document, which is a good start for a presentation that needs more than a
template offers.

Every template takes `lang` (such as `"de"` or `"en-GB"`), which decides
how dates and numbers are written, and `labels`: the fixed words of the
slides, each with an English default. The names of the labels are listed
with each template.

A good title says what the slide shows ("31 plants run, and no customer has
left"), not what it is about ("Key figures"). The template cannot know that
sentence: every label that is a title takes it. Left at its default, the
title only names the topic. `kheru check` notices that where it has up to
three words.

Lists of `figures` are key figures: `value`, `label`, and optionally
`detail`, `trend` (`up`, `down`, `flat`) and `state` (`good`, `warning`,
`bad`, `neutral`). Up to six fit on a slide. Steps of a timeline have
`when`, `title`, and optionally `text` and `state` (`done`, `active`,
`planned`, `warning`); up to eight fit. People have `name`, and optionally
`role` and `text`; up to twelve fit.

## pitch.json: a pitch to investors

| Name | What it holds |
|---|---|
| `company`, `claim`, `round`, `date`, `contact` | The name, the one sentence on the title slide, the round, the day (`2026-12-18`), and the line on the last slide. |
| `problem` | `points` (a list of sentences), `summary` (optional). |
| `solution` | `title`, `what` and `gain` (two lists). |
| `traction` | Optional. `title`, `figures`. |
| `revenue` | Optional. `title`, `unit`, `periods`, `streams` (each `name` and `values`, one per period), `summary`, `source`. Drawn as stacked columns. |
| `market` | Optional. `title`, `chart_title`, `segments` and `shares` for a ring, `points`, `size`, `source`. |
| `roadmap` | Optional. Steps of a timeline. |
| `team` | Optional. People. |
| `quote` | Optional. `text`, `by`, `role`. |
| `ask` | `raise` and `deliver` (two lists), `deliver_by` (a year). |

Labels: `problem`, `what_we_do`, `customer_gets`, `roadmap`, `team`,
`customer_view`, `ask`, `raise`, `deliver_by`, `thanks`, `confidential`,
`share`.

## report.json: a business report

| Name | What it holds |
|---|---|
| `title`, `organisation`, `period`, `date`, `contact` | What the report is, whose, for which time. |
| `summary` | `points`, `headline` (optional). |
| `figures` | Optional. Key figures. |
| `sections` | One slide each, listed in the contents. A section has `title`, `takeaway`, `source` and `highlight` (a series or category of the chart that keeps its colour while the others become grey; all optional) and one of: `chart` with `points` beside it, `chart` alone, `table`, or `points` alone. A `chart` has `kind` (`column`, `bar`, `line`, `area`), `categories`, `series` (each `name` and `values`), and optionally `unit` and `format` (such as `0.0`). A `table` has `header`, `rows`, and optionally `total`. |
| `outlook` | Optional. `chances` and `risks` (two lists). |
| `next_steps` | Optional. A list. |

Labels: `contents`, `summary`, `figures`, `outlook`, `chances`, `risks`,
`next_steps`, `thanks`.

## project-status.json: the status of a project

| Name | What it holds |
|---|---|
| `project`, `period`, `date`, `audience`, `author` | The project, the month, the day, who the status is for. |
| `status` | Up to ten topics: `label`, `state`, `text`, `badge` (optional). |
| `headline` | Optional. The one sentence under the status. |
| `figures` | Optional. Key figures. |
| `milestones` | Optional. Steps of a timeline. |
| `trend` | Optional. A line chart: `title`, `unit`, `periods`, `series`, `summary`, `source`. |
| `budget` | Optional. A table: `header`, `rows`, `total` and `source` (optional). |
| `risks` | Optional. Cards: `level`, `title`, `text`. |
| `next_steps` | `until`, `steps`. |
| `decisions` | Optional. A list, shown beside the next steps. |

Labels: `status_for`, `status_word`, `status`, `figures`, `milestones`,
`budget`, `risks`, `next_steps`, `until`, `next_steps_until`, `decisions`.

## training.json: a training course

| Name | What it holds |
|---|---|
| `title`, `subtitle`, `trainer`, `date`, `duration`, `contact` | The course. `trainer` and `duration` go into the notes of the first slide. |
| `goals` | Optional. What people can do afterwards. |
| `modules` | Each opens with a slide of its own and has `title`, `summary` (optional) and `lessons`. A lesson is one slide: `title`, `points`, and optionally `note` (speaker notes), `example` (shown in a box) and `exercise` (a slide of its own: `task`, `steps`, `time`). |
| `takeaways` | Optional. Up to twelve short sentences. |
| `resources` | Optional. Where to find help. |

Labels: `goals`, `agenda`, `exercise`, `example`, `takeaways`, `help`,
`questions`.

## company.json: a company introduction

| Name | What it holds |
|---|---|
| `company`, `claim`, `date` | The name and the sentence under it. |
| `about` | `text` (a paragraph), `points`, `title` (optional). |
| `facts` | Optional. Key figures. |
| `history` | Optional. Steps of a timeline. |
| `offer` | Optional. Up to twelve cards: `title`, and optionally `kicker` and `text`. |
| `markets` | Optional. `title`, `segments` and `shares` for a ring, `points`, `source`. |
| `quote` | Optional. `text`, `by`, `role`. |
| `team` | Optional. People. |
| `contact` | `line` (on the last slide), `address` (optional, in its notes). |

Labels: `in_figures`, `introduction`, `history`, `offer`, `customers`,
`team`, `contact`, `share`.

## A company design

The templates use the built-in themes. For your own colours and fonts,
change `theme` in a copy (see "The presentation" in `docs/FORMAT.md`), or put
`"template": "company.pptx"` into a copy to use the layouts of your own
PowerPoint template.
