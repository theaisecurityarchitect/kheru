//! What makes a presentation good rather than only correct.
//!
//! The checks in `check` find what is broken: text off the slide, pale
//! letters. This looks at the deck the way an experienced colleague would:
//! does a title say something, is there one thing to see, is a chart about a
//! point? The rules and where they come from are in `docs/GOOD_SLIDES.md`.
//!
//! Advice is no warning. A deck may have good reasons to do otherwise, so it
//! never stops anything, not even with `--strict`.

use std::collections::{BTreeMap, BTreeSet};

use crate::decode::Problem;
use crate::layout::Builder;
use crate::model::{Block, ChartEl, ChartKind, Content, Document, Layout, Slide, TableEl};
use crate::scene::{SceneSlide, Shape, flat};

/// The most pieces of advice given: more than that nobody follows.
const MOST: usize = 40;
/// A title with no more words than this names a topic and says nothing.
const TOPIC_WORDS: usize = 3;
/// A title with more words than this is not taken in at a glance.
const TITLE_WORDS: usize = 15;
/// The most points of a list that are read as one.
const POINTS: usize = 6;
/// The most words of a slide that are read while somebody speaks.
const WORDS: usize = 90;
/// The most slices of a pie that can be told apart.
const SLICES: usize = 6;
/// The most series of a chart that can be told apart by colour.
const SERIES: usize = 5;
/// The most rows of a table that are taken in on a slide.
const ROWS: usize = 12;
/// From how many slides on a deck needs sections.
const SECTIONS: usize = 15;
/// How many slides of text alone may follow each other.
const TEXT_RUN: usize = 2;
/// How deep in columns and groups is looked.
const DEPTH: usize = 8;

/// What a slide holds, as far as the advice asks.
#[derive(Default)]
struct Held<'a> {
    charts: Vec<(String, &'a ChartEl)>,
    tables: Vec<(String, &'a TableEl)>,
    /// Lists by the number of their points.
    lists: Vec<(String, usize)>,
    /// Whether there is anything but plain text.
    seen: bool,
    /// Whether there is any text.
    text: bool,
}

fn look<'a>(content: &'a Content, path: &str, depth: usize, held: &mut Held<'a>) {
    for (i, block) in content.0.iter().enumerate() {
        let at = format!("{path}/{i}");
        match block {
            Block::Par(_) | Block::Heading(_) => held.text = true,
            Block::List(l) => {
                held.text = true;
                held.lists.push((at, l.items.len()));
            }
            // Numbered lists are steps or contents, which are as many as
            // they are.
            Block::Enum(_) => held.text = true,
            Block::Columns(c) if depth < DEPTH => {
                for (k, column) in c.columns.iter().enumerate() {
                    look(column, &format!("{at}/columns/{k}"), depth + 1, held);
                }
            }
            Block::Text(t) if depth < DEPTH => {
                look(&t.content, &format!("{at}/content"), depth + 1, held);
            }
            Block::Group(g) if depth < DEPTH => {
                look(&g.elements, &format!("{at}/elements"), depth + 1, held);
            }
            Block::Cards(c) if depth < DEPTH => {
                held.seen = true;
                for (k, card) in c.items.iter().enumerate() {
                    look(&card.text, &format!("{at}/items/{k}/text"), depth + 1, held);
                }
            }
            Block::Shape(shape) if depth < DEPTH => {
                held.seen = true;
                look(&shape.content, &format!("{at}/content"), depth + 1, held);
            }
            // A line between two texts shows nothing.
            Block::Line(_) => {}
            Block::Chart(c) => {
                held.seen = true;
                held.charts.push((at, c));
            }
            Block::Table(t) => {
                held.seen = true;
                held.tables.push((at, t));
            }
            _ => held.seen = true,
        }
    }
}

fn held<'a>(slide: &'a Slide, path: &str) -> Held<'a> {
    let mut held = Held::default();
    for (content, name) in [
        (&slide.content, "content"),
        (&slide.left, "left"),
        (&slide.right, "right"),
        (&slide.elements, "elements"),
    ] {
        look(content, &format!("{path}/{name}"), 0, &mut held);
    }
    if !slide.bullets.is_empty() {
        held.text = true;
        held.lists
            .push((format!("{path}/bullets"), slide.bullets.len()));
    }
    if let Some(c) = &slide.chart {
        held.charts.push((format!("{path}/chart"), c));
    }
    if let Some(t) = &slide.table {
        held.tables.push((format!("{path}/table"), t));
    }
    held.seen |= slide.chart.is_some()
        || slide.table.is_some()
        || slide.picture.is_some()
        || slide.background_picture.is_some()
        || slide.diagram.is_some()
        || slide.code.is_some()
        || slide.equation.is_some()
        || slide.quote.is_some()
        || !slide.numbers.is_empty()
        || !slide.timeline.is_empty()
        || !slide.team.is_empty();
    held
}

/// The words of a text in lower case, without marks.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether the words of a text can be counted by its spaces: not in
/// Chinese, Japanese, Thai and the like.
fn spaced(text: &str) -> bool {
    !text.chars().any(|c| {
        matches!(u32::from(c), 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF
            | 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x2_0000..=0x3_FFFF)
    })
}

/// How many words a laid out slide shows, without footers and tables.
fn shown(slide: &SceneSlide) -> usize {
    let mut all: Vec<&Shape> = Vec::new();
    flat(&slide.shapes, &mut all);
    all.iter()
        .filter(|s| !s.decorative && s.name != "Source")
        .filter_map(|s| s.text())
        .map(|t| t.plain().split_whitespace().count())
        .sum()
}

/// Looks at a document and its slides and says what could be better.
pub(crate) fn of(doc: &Document, slides: &[SceneSlide]) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    let mut titles: BTreeMap<String, usize> = BTreeMap::new();
    let mut texts_in_a_row = 0;
    let mut figures: Option<usize> = None;
    let mut sourced = false;
    let visible = |s: &&Slide| !s.hidden;
    for (i, slide) in doc.slides.iter().enumerate() {
        if slide.hidden {
            continue;
        }
        let path = format!("/slides/{i}");
        let kind = Builder::infer(slide, i);
        let held = held(slide, &path);
        sourced |= !slide.source.is_empty();
        let frame = matches!(
            kind,
            Layout::Title
                | Layout::Section
                | Layout::Closing
                | Layout::Statement
                | Layout::Quote
                | Layout::Blank
        );
        let title = slide.title.to_plain();
        let count = title.split_whitespace().count();
        let at = format!("{path}/title");
        if count > 0 && spaced(&title) {
            if !frame
                && count <= TOPIC_WORDS
                && (held.seen || held.text)
                && !crate::proof::is_sentence(&title, doc.lang.as_deref())
            {
                out.push(
                    Problem::new(&at, format!("the title \"{}\" names a topic", title.trim()))
                        .hint("say in one sentence what the slide shows, so that the titles alone tell the story"),
                );
            }
            if kind != Layout::Statement && count > TITLE_WORDS {
                out.push(
                    Problem::new(&at, format!("the title has {count} words"))
                        .hint("up to 15 words on two lines are taken in at a glance; two messages are two slides"),
                );
            }
        }
        let key = words(&title).join(" ");
        if !key.is_empty() && !frame {
            if let Some(before) = titles.get(&key) {
                out.push(
                    Problem::new(
                        &at,
                        format!("slide {} has the same title", before + 1),
                    )
                    .hint("say what is new on this slide; titles that differ also help people who navigate by them"),
                );
            } else {
                titles.insert(key, i);
            }
        }
        // A takeaway that repeats the title wastes the second best place.
        let (a, b): (BTreeSet<String>, BTreeSet<String>) = (
            words(&title).into_iter().collect(),
            words(&slide.takeaway.to_plain()).into_iter().collect(),
        );
        if a.len() > 2 && a.intersection(&b).count() * 4 >= a.len() * 3 {
            out.push(
                Problem::new(
                    format!("{path}/takeaway"),
                    "the takeaway says the same as the title",
                )
                .hint("leave it out, or say what follows from it"),
            );
        }
        for (at, points) in &held.lists {
            if *points > POINTS {
                out.push(
                    Problem::new(at, format!("the list has {points} points"))
                        .hint("group them, keep the few that matter, or show them as cards, steps or a table"),
                );
            }
        }
        let only_text = !frame && held.text && !held.seen;
        texts_in_a_row = if only_text { texts_in_a_row + 1 } else { 0 };
        if texts_in_a_row == TEXT_RUN + 1 {
            out.push(
                Problem::new(
                    &path,
                    format!("this is slide {texts_in_a_row} in a row with nothing but text"),
                )
                .hint(
                    "show one of them: as cards with icons, steps, a diagram, figures or a picture",
                ),
            );
        }
        if let Some(scene) = slides.get(i).filter(|s| s.path == path) {
            let words = shown(scene);
            if words > WORDS && held.tables.is_empty() {
                out.push(
                    Problem::new(&path, format!("the slide has {words} words"))
                        .hint("nobody reads that and listens; keep what has to be seen and put the rest into \"notes\""),
                );
            }
        }
        if let Some(scene) = slides.get(i).filter(|s| s.path == path) {
            for shape in &scene.shapes {
                if shape
                    .play()
                    .is_some_and(|p| p.video && p.heard && p.tracks.is_empty())
                {
                    out.push(
                        Problem::new(&shape.path, "the film can be heard but has no subtitles")
                            .hint("if somebody speaks in it, add \"subtitles\": [{\"src\": \"film.vtt\", \"lang\": \"en\"}]; if its sound does not matter, \"muted\": true"),
                    );
                }
            }
        }
        for (at, chart) in &held.charts {
            chart_advice(chart, at, &mut out);
        }
        // With several charts nobody can say which one is meant.
        if let [(_, chart)] = held.charts.as_slice() {
            out.extend(crate::proof::look(
                &title,
                chart,
                &chart.categories,
                &format!("{path}/title"),
            ));
        }
        for (at, table) in &held.tables {
            if table.rows.len() > ROWS {
                out.push(
                    Problem::new(at, format!("the table has {} rows", table.rows.len()))
                        .hint("show the rows the slide is about, or a chart; the whole table can go to the end of the deck"),
                );
            }
        }
        if !held.charts.is_empty() || !held.tables.is_empty() {
            figures.get_or_insert(i);
        }
    }
    if let Some(first) = figures.filter(|_| !sourced) {
        out.push(
            Problem::new(
                format!("/slides/{first}"),
                "no slide says where its figures come from",
            )
            .hint("add a \"source\" to the slides with charts and tables"),
        );
    }
    let count = doc.slides.iter().filter(visible).count();
    if count > SECTIONS && !doc.slides.iter().any(|s| s.section.is_some()) {
        out.push(
            Problem::new(
                "/slides",
                format!("{count} slides follow each other without a section"),
            )
            .hint("part them with \"section\" slides, and begin with a summary"),
        );
    }
    if out.len() > MOST {
        let more = out.len() - MOST;
        out.truncate(MOST);
        out.push(Problem::new(
            "",
            format!("{more} more pieces of advice are not shown"),
        ));
    }
    out
}

fn chart_advice(chart: &ChartEl, at: &str, out: &mut Vec<Problem>) {
    let points = chart
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0);
    let plain = chart.highlight.0.is_empty();
    match chart.kind {
        ChartKind::Pie | ChartKind::Doughnut => {
            if points > SLICES {
                out.push(
                    Problem::new(at, format!("the pie has {points} slices"))
                        .hint("sort them into a bar chart, or put the small ones together"),
                );
            }
        }
        ChartKind::Waterfall
        | ChartKind::Funnel
        | ChartKind::Histogram
        | ChartKind::BoxPlot
        | ChartKind::Sunburst
        | ChartKind::Treemap
        | ChartKind::Pareto => {}
        _ => {
            if chart.series.len() > SERIES && plain {
                out.push(
                    Problem::new(
                        at,
                        format!("{} series in as many colours", chart.series.len()),
                    )
                    .hint("name the one that matters in \"highlight\"; the others become grey"),
                );
            }
        }
    }
}
