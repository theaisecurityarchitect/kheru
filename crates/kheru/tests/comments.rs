//! Comments on slides: in a new presentation and added to a file.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, check, render};
use kheru_ooxml::ns;

const DECK: &str = r#"{"kheru": 1, "info": {"author": "Ada Lovelace", "date": "2026-12-18"}, "slides": [
  {"title": "Plan", "comments": [
     "Is ten enough?",
     {"comment": "A second office.\nSee the figures.", "author": "Grace Hopper",
      "date": "2026-12-17T09:30:00Z", "x": "50%", "y": 216,
      "replies": [{"comment": "Agreed."}, {"comment": "Budget?", "author": "Öznur Çelik", "initials": "ÖÇ"}]}]},
  {"title": "No comments"},
  {"title": "Markup", "comments": [{"comment": "<b> & \"quotes\"", "author": "Grace Hopper"}]}
]}"#;

fn make(json: &str, assets: &Assets) -> kheru::Output {
    render(json.as_bytes(), assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"))
}

fn problems(json: &str, assets: &Assets) -> Vec<kheru::Problem> {
    check(json.as_bytes(), assets, &Limits::default())
        .err()
        .map(|f| f.problems)
        .unwrap_or_default()
}

/// The comments of a slide, as the text of their part.
fn comments(pkg: &kheru_ooxml::opc::Package, slide: &str) -> Option<String> {
    let parts = pkg.targets_by_type(slide, ns::rel::COMMENTS);
    assert!(parts.len() <= 1, "{parts:?}");
    parts.first().map(|name| text(pkg, name))
}

#[test]
fn comments_are_written_with_their_authors_and_answers() {
    let out = make(DECK, &Assets::new());
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let authors = pkg.targets_by_type("/ppt/presentation.xml", ns::rel::COMMENT_AUTHORS);
    assert_eq!(authors, ["/ppt/commentAuthors.xml"]);
    let list = text(&pkg, &authors[0]);
    // Each person once, with the number of the last comment.
    assert!(
        list.contains(r#"<p:cmAuthor id="0" name="Ada Lovelace" initials="AL" lastIdx="2""#),
        "{list}"
    );
    assert!(
        list.contains(r#"<p:cmAuthor id="1" name="Grace Hopper" initials="GH" lastIdx="2""#),
        "{list}"
    );
    assert!(
        list.contains(r#"name="Öznur Çelik" initials="ÖÇ" lastIdx="1""#),
        "{list}"
    );

    let one = comments(&pkg, "/ppt/slides/slide1.xml").unwrap();
    // Without a name the author and the date of the presentation sign.
    assert!(one.contains(r#"<p:cm authorId="0" dt="2026-12-18T00:00:00" idx="1"><p:pos x="80" y="80"/><p:text>Is ten enough?</p:text>"#), "{one}");
    // Half of 960 points and 216 points, in 576ths of an inch.
    assert!(
        one.contains(
            r#"<p:cm authorId="1" dt="2026-12-17T09:30:00" idx="1"><p:pos x="3840" y="1728"/>"#
        ),
        "{one}"
    );
    assert!(one.contains("A second office.\nSee the figures."));
    // The answers name what they answer.
    assert_eq!(
        one.matches(r#"<p15:parentCm authorId="1" idx="1"/>"#)
            .count(),
        2
    );
    assert!(one.contains(r#"<p:cm authorId="0" dt="2026-12-18T00:00:00" idx="2">"#));
    assert_eq!(comments(&pkg, "/ppt/slides/slide2.xml"), None);
    let three = comments(&pkg, "/ppt/slides/slide3.xml").unwrap();
    assert!(three.contains(r#"authorId="1""#) && three.contains(r#"idx="2""#));
    assert!(three.contains("&lt;b&gt; &amp; \"quotes\""), "{three}");

    // A presentation without comments names no authors.
    let out = make(
        r#"{"kheru": 1, "slides": [{"title": "x"}]}"#,
        &Assets::new(),
    );
    let pkg = sound(&out.pptx);
    assert!(pkg.names().all(|n| !n.contains("omment")));
    // Nobody named anywhere: the comment still has an author.
    let out = make(
        r#"{"kheru": 1, "slides": [{"title": "x", "comments": ["Hm"]}]}"#,
        &Assets::new(),
    );
    let pkg = sound(&out.pptx);
    assert!(text(&pkg, "/ppt/commentAuthors.xml").contains(r#"name="Author" initials="A""#));
    assert!(
        !comments(&pkg, "/ppt/slides/slide1.xml")
            .unwrap()
            .contains("dt=")
    );
}

#[test]
fn what_is_wrong_with_a_comment_is_said() {
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "x", "comments": [
            {"comment": "  "},
            {"comment": "a", "author": "two\nlines"},
            {"comment": "a", "initials": "ABCDEFGHIJ"},
            {"comment": "a", "date": "2026-02-30"},
            {"comment": "a", "replies": [{"comment": "b", "date": "soon"}]},
            {"comment": "a", "author": "Eve\u202eecarG"},
            {"comment": "a", "date": "1899-12-31"}
        ]}]}"#,
        &Assets::new(),
    );
    let paths: Vec<&str> = p.iter().map(|p| p.path.as_str()).collect();
    for wanted in [
        "/slides/0/comments/0/comment",
        "/slides/0/comments/1/author",
        "/slides/0/comments/2/initials",
        "/slides/0/comments/3/date",
        "/slides/0/comments/4/replies/0/date",
        "/slides/0/comments/5/author",
        "/slides/0/comments/6/date",
    ] {
        assert!(paths.contains(&wanted), "{wanted} is missing in {p:?}");
    }
    assert_eq!(p.len(), 7, "{p:?}");
    assert!(p[6].hint.as_deref().unwrap().contains("1900"), "{p:?}");
    let p = problems(
        r#"{"kheru": 1, "slides": [{"title": "x", "comments": [{"author": "x"}, 7]}]}"#,
        &Assets::new(),
    );
    assert_eq!(p[0].path, "/slides/0/comments/0");
    assert_eq!(p[1].path, "/slides/0/comments/1");
    // What cannot stand in a file is left out of the text.
    // Every way to end a line is a line end.
    let out = make(
        "{\"kheru\": 1, \"slides\": [{\"title\": \"x\", \"comments\": [\"a\\u0000b\\u000bc\\ufffe\", \"1\\r\\n2\\r3\\n4\"]}]}",
        &Assets::new(),
    );
    let pkg = sound(&out.pptx);
    let one = comments(&pkg, "/ppt/slides/slide1.xml").unwrap();
    assert!(one.contains("<p:text>abc</p:text>"), "{one}");
    assert!(one.contains("<p:text>1\n2\n3\n4</p:text>"), "{one}");
}

#[test]
fn comments_are_limited() {
    let many: Vec<String> = (0..30).map(|i| format!("\"c{i}\"")).collect();
    let json = format!(
        r#"{{"kheru": 1, "slides": [{{"title": "x", "comments": [{}]}}]}}"#,
        many.join(",")
    );
    let limits = Limits {
        max_comments: 20,
        ..Limits::default()
    };
    let err = render(json.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert!(
        err.problems[0].message.contains("more than 20 comments"),
        "{err}"
    );
    // Answers count, and so do comments added to a file.
    let answers = [r#"{"comment": "r"}"#; 10].join(",");
    let json = format!(
        r#"{{"kheru": 1, "slides": [{{"title": "x", "comments": [
        {{"comment": "c", "replies": [{answers}]}}, {{"comment": "d", "replies": [{answers}]}}]}}]}}"#
    );
    let err = render(json.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert!(
        err.problems[0].message.contains("more than 20 comments"),
        "{err}"
    );
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), make(DECK, &Assets::new()).pptx);
    let json = format!(
        r#"{{"kheru": 1, "edit": "deck.pptx", "changes": [{{"slide": 2, "comments": [{}]}}]}}"#,
        many.join(",")
    );
    let err = render(json.as_bytes(), &assets, &limits).unwrap_err();
    assert!(
        err.problems[0].message.contains("more than 20 comments"),
        "{err}"
    );
    let replies: Vec<&str> = vec![r#"{"comment": "r"}"#; 101];
    let json = format!(
        r#"{{"kheru": 1, "slides": [{{"title": "x", "comments": [{{"comment": "c", "replies": [{}]}}]}}]}}"#,
        replies.join(",")
    );
    let p = problems(&json, &Assets::new());
    assert_eq!(p[0].path, "/slides/0/comments/0/replies");
    let long = "x".repeat(5001);
    let json = format!(r#"{{"kheru": 1, "slides": [{{"title": "x", "comments": ["{long}"]}}]}}"#);
    assert_eq!(
        problems(&json, &Assets::new())[0].path,
        "/slides/0/comments/0/comment"
    );
}

#[test]
fn comments_are_added_to_a_file_and_those_it_has_stay() {
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), make(DECK, &Assets::new()).pptx);
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [
        {"slide": 1, "comments": [{"comment": "One more.", "author": "Grace Hopper"}]},
        {"slide": 2, "comments": [{"comment": "A first one here.", "author": "Linus"}]},
        {"slide": 1, "comments": ["And another."]},
        {"add": {"title": "New", "comments": [{"comment": "On a new slide.", "author": "Linus"}]}}
    ]}"#;
    let out = make(json, &assets);
    assert_eq!(out.warnings, Vec::new());
    let pkg = sound(&out.pptx);
    let one = comments(&pkg, "/ppt/slides/slide1.xml").unwrap();
    assert!(one.contains("Is ten enough?") && one.contains("Budget?"));
    // Grace Hopper had written two comments; this is her third. Its mark
    // stands below the one that is in the column of marks already, and
    // the next one below it.
    assert!(
        one.contains(r#"authorId="1" idx="3"><p:pos x="80" y="240"/><p:text>One more.</p:text>"#),
        "{one}"
    );
    assert!(
        one.contains(r#"<p:pos x="80" y="400"/><p:text>And another."#),
        "{one}"
    );
    assert_eq!(one.matches("<p:cm ").count(), 6);
    assert!(
        comments(&pkg, "/ppt/slides/slide2.xml")
            .unwrap()
            .contains("A first one here.")
    );
    let list = text(&pkg, "/ppt/commentAuthors.xml");
    assert_eq!(list.matches("<p:cmAuthor ").count(), 5, "{list}");
    assert!(
        list.contains(r#"name="Grace Hopper" initials="GH" lastIdx="3""#),
        "{list}"
    );
    assert!(
        list.contains(r#"id="3" name="Linus" initials="L" lastIdx="2""#),
        "{list}"
    );
    assert!(list.contains(r#"id="4" name="Author""#), "{list}");
    // Only one list of authors.
    assert_eq!(
        pkg.names().filter(|n| n.contains("commentAuthors")).count(),
        1
    );

    // Comments leave with their slide, and a template forgets them all.
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [{"slide": 1, "remove": true}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    assert_eq!(
        pkg.names()
            .filter(|n| n.starts_with("/ppt/comments/"))
            .count(),
        1
    );
    let json = r#"{"kheru": 1, "template": "deck.pptx", "slides": [{"title": "Fresh", "comments": ["Mine"]}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    assert_eq!(
        pkg.names()
            .filter(|n| n.starts_with("/ppt/comments/"))
            .count(),
        1
    );
    let authors = pkg.targets_by_type("/ppt/presentation.xml", ns::rel::COMMENT_AUTHORS);
    assert_eq!(authors.len(), 1);
    let list = text(&pkg, &authors[0]);
    assert!(
        !list.contains("Grace") && list.contains(r#"name="Author""#),
        "{list}"
    );
}

#[test]
fn a_number_is_not_given_twice_when_the_list_of_authors_is_behind() {
    // The file says its author wrote nothing yet, but has a comment of theirs.
    let deck = make(DECK, &Assets::new()).pptx;
    let mut pkg = sound(&deck);
    let list = text(&pkg, "/ppt/commentAuthors.xml").replace("lastIdx=\"2\"", "lastIdx=\"0\"");
    let kind = pkg
        .get("/ppt/commentAuthors.xml")
        .unwrap()
        .content_type
        .clone();
    pkg.put_xml("/ppt/commentAuthors.xml", &kind, list).unwrap();
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), pkg.write().unwrap());
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [
        {"slide": 1, "comments": [{"comment": "Late.", "author": "Ada Lovelace"}]}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    let one = comments(&pkg, "/ppt/slides/slide1.xml").unwrap();
    assert!(
        one.contains(r#"authorId="0" idx="3"><p:pos x="80" y="240"/><p:text>Late."#),
        "{one}"
    );

    // The same on a slide other than the one the old comments are on:
    // Grace Hopper has comment 1 on the first slide and 2 on the third;
    // the list is made to say she wrote none.
    let mut pkg = sound(&deck);
    let list = text(&pkg, "/ppt/commentAuthors.xml").replace(
        r#"initials="GH" lastIdx="2""#,
        r#"initials="GH" lastIdx="0""#,
    );
    assert!(
        list.contains(r#"name="Grace Hopper" initials="GH" lastIdx="0""#),
        "{list}"
    );
    pkg.put_xml("/ppt/commentAuthors.xml", &kind, list).unwrap();
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), pkg.write().unwrap());
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [
        {"slide": 2, "comments": [{"comment": "Elsewhere.", "author": "Grace Hopper"}]}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    let two = comments(&pkg, "/ppt/slides/slide2.xml").unwrap();
    assert!(two.contains(r#"authorId="1" idx="3">"#), "{two}");

    // A comment names a person the list has lost: the number of that
    // person is not given to somebody new.
    let mut pkg = sound(&deck);
    let list = text(&pkg, "/ppt/commentAuthors.xml");
    let from = list.find(r#"<p:cmAuthor id="2""#).unwrap();
    let to = from + list[from..].find("/>").unwrap() + 2;
    let list = format!("{}{}", &list[..from], &list[to..]);
    pkg.put_xml("/ppt/commentAuthors.xml", &kind, list).unwrap();
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), pkg.write().unwrap());
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "changes": [
        {"slide": 2, "comments": [{"comment": "Hello.", "author": "Somebody New"}]}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    let list = text(&pkg, "/ppt/commentAuthors.xml");
    assert!(list.contains(r#"id="3" name="Somebody New""#), "{list}");
    let two = comments(&pkg, "/ppt/slides/slide2.xml").unwrap();
    assert!(two.contains(r#"authorId="3" idx="1">"#), "{two}");

    // What is called the list of authors but is something else is refused.
    let mut pkg = sound(&deck);
    pkg.put_xml(
        "/ppt/commentAuthors.xml",
        &kind,
        format!(r#"<p:sld xmlns:p="{}"/>"#, ns::P),
    )
    .unwrap();
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), pkg.write().unwrap());
    let err = render(json.as_bytes(), &assets, &Limits::default()).unwrap_err();
    assert!(
        err.to_string().contains("is not a list of the people"),
        "{err}"
    );
}

/// The comments of a slide in the form PowerPoint writes since 2021.
fn newer(pkg: &kheru_ooxml::opc::Package, slide: &str) -> Vec<String> {
    let rel = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
    pkg.targets_by_type(slide, rel)
        .iter()
        .map(|n| text(pkg, n))
        .collect()
}

const NEWER: &str = r#"{"kheru": 1, "info": {"author": "Ada Lovelace", "date": "2026-12-18"}, "slides": [
  {"title": "Plan", "comments": [
     {"comment": "Done & dusted.\nReally.", "settled": true, "replies": [{"comment": "Yes", "author": "Grace Hopper"}]},
     {"comment": "Open", "author": "Grace Hopper", "x": 100, "y": 50}]},
  {"title": "Second", "comments": ["On two"]}
]}"#;

#[test]
fn settled_comments_are_written_in_the_newer_form() {
    let out = make(NEWER, &Assets::new());
    let pkg = sound(&out.pptx);
    assert!(comments(&pkg, "/ppt/slides/slide1.xml").is_none());
    let one = newer(&pkg, "/ppt/slides/slide1.xml").concat();
    assert!(one.contains("status=\"resolved\"") && one.matches("status=").count() == 1);
    assert!(one.contains("<a:t>Done &amp; dusted.</a:t>") && one.contains("<a:t>Really.</a:t>"));
    assert!(one.contains("sldId=\"256\"") && one.contains("<p188:pos x=\"1270000\""));
    assert!(newer(&pkg, "/ppt/slides/slide2.xml")[0].contains("sldId=\"257\""));
    assert!(text(&pkg, "/ppt/slides/slide1.xml").contains("commentRel"));
    let people = text(&pkg, "/ppt/authors.xml");
    assert_eq!(people.matches("<p188:author ").count(), 2);
    // Every number is given once.
    let ids: Vec<&str> = one
        .split(" id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    assert_eq!(out.pptx, make(NEWER, &Assets::new()).pptx);
}

#[test]
fn comments_are_added_in_the_form_the_file_has() {
    let mut assets = Assets::new();
    assets.insert("deck.pptx".into(), make(NEWER, &Assets::new()).pptx);
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "info": {"date": "2026-12-19"}, "changes": [
        {"slide": 1, "comments": [{"comment": "More", "author": "Ada Lovelace"}]},
        {"slide": 2, "copy": true, "comments": [{"comment": "Copy", "author": "Alan Turing"}]}]}"#;
    let pkg = sound(&make(json, &assets).pptx);
    let one = newer(&pkg, "/ppt/slides/slide1.xml");
    assert_eq!(one.len(), 1);
    assert!(one[0].contains(">More<") && one[0].contains(">Open<"));
    let copy = pkg
        .names()
        .filter(|n| n.starts_with("/ppt/slides/slide"))
        .find(|n| newer(&pkg, n).concat().contains(">Copy<"))
        .unwrap();
    assert_eq!(text(&pkg, copy).matches("commentRel ").count(), 1);
    let people = text(&pkg, "/ppt/authors.xml");
    assert_eq!(people.matches("name=\"Ada Lovelace\"").count(), 1);
    assert!(people.contains("Alan Turing"));
    // Without a date it is an error: there is no clock to ask.
    let json =
        r#"{"kheru": 1, "edit": "deck.pptx", "changes": [{"slide": 2, "comments": ["More"]}]}"#;
    let p = problems(json, &assets);
    assert_eq!(p[0].path, "/changes/0/comments/0");
    // A file in the older form cannot say that a matter is settled.
    assets.insert("old.pptx".into(), make(DECK, &Assets::new()).pptx);
    let json = r#"{"kheru": 1, "edit": "old.pptx", "changes": [{"slide": 2, "comments": [{"comment": "a", "settled": true}]}]}"#;
    let p = problems(json, &assets);
    assert!(p[0].message.contains("older form"), "{p:?}");
}

#[test]
fn the_same_comment_added_again_gets_a_number_of_its_own() {
    let json = r#"{"kheru": 1, "edit": "deck.pptx", "info": {"date": "2026-12-19"}, "changes": [
        {"slide": 1, "comments": [{"comment": "More", "author": "Ada Lovelace"}]}]}"#;
    let mut file = make(NEWER, &Assets::new()).pptx;
    for _ in 0..2 {
        let mut assets = Assets::new();
        assets.insert("deck.pptx".into(), file);
        file = make(json, &assets).pptx;
    }
    let all = newer(&sound(&file), "/ppt/slides/slide1.xml").concat();
    let mut ids: Vec<&str> = all
        .split(" id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(ids.len(), 5);
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 5);
}
