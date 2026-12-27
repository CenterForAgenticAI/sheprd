use super::*;

fn links(text: &str) -> Vec<(String, Option<String>)> {
    of_agent(text)
        .into_iter()
        .filter_map(|found| match found {
            Found::Link { url, title } => Some((url, title)),
            _ => None,
        })
        .collect()
}

#[test]
fn links_are_named_by_their_text_and_kept_once() {
    let found = links(
        "Opened https://example.com/a_b. Then (see https://example.com/w_(x)) and \
         [the PR](https://example.com/a_b), **https://example.com/bold**.",
    );
    assert_eq!(
        found,
        [
            ("https://example.com/a_b".into(), Some("the PR".into())),
            ("https://example.com/w_(x)".into(), None),
            ("https://example.com/bold".into(), None),
        ]
    );
    assert_eq!(
        links("Running at `http://localhost:3000/`"),
        [("http://localhost:3000/".into(), None)]
    );
    assert_eq!(
        links("| PR |\n|---|\n| [#1](https://example.com/1) |"),
        [("https://example.com/1".into(), Some("#1".into()))]
    );
}

#[test]
fn examples_secrets_and_other_schemes_are_not_links() {
    for text in [
        "```sh\ncurl https://example.com/install\n```",
        "`curl https://example.com`",
        "[x](javascript:alert(1))",
        "https://user:secret@example.com/",
        "[mail](mailto:a@example.com)",
        "![shot](https://example.com/shot.png)",
        "https://",
    ] {
        assert!(links(text).is_empty(), "{text}");
    }
}

#[test]
fn only_a_link_alone_in_its_paragraph_is_a_file() {
    let files = |text: &str| {
        of_agent(text)
            .into_iter()
            .filter(|found| matches!(found, Found::File { .. }))
            .count()
    };
    assert_eq!(files("Here:\n\n[a.pdf](</tmp/a b.pdf>)\n\nDone."), 1);
    assert_eq!(files("See [main.rs](/src/main.rs:12) here."), 0);
    assert_eq!(files("[one](/a) [two](/b)"), 0);
    assert_eq!(files("[site](https://example.com)"), 0);
}

#[test]
fn a_video_written_as_a_picture_is_a_file() {
    let files = |text: &str| {
        of_agent(text)
            .into_iter()
            .filter_map(|found| match found {
                Found::File { target, label } => Some((target, label)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        files("Ready:\n\n![Simple tour](</tmp/a b.MP4> \"36 scenes\")\n\nDone."),
        [("/tmp/a b.MP4".into(), "Simple tour".into())]
    );
    for text in [
        "![shot](/tmp/a.png)",
        "See ![clip](/tmp/a.mp4) here.",
        "![web](https://example.com/a.mp4)",
    ] {
        assert!(files(text).is_empty(), "{text}");
    }
}

#[test]
fn a_live_page_takes_its_title() {
    let page = |html: &str| {
        of_agent(&format!("Look:\n\n```html\n{html}\n```"))
            .into_iter()
            .find_map(|found| match found {
                Found::Page { title, .. } => Some(title),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        page("<!doctype html><title>Usage &amp; cost</title>"),
        Some("Usage & cost".into())
    );
    assert_eq!(
        page("<header>no</header><h1 class=\"x\">Four <em>ideas</em></h1>"),
        Some("Four ideas".into())
    );
    assert_eq!(page("<p>İ plain"), None);
}

#[test]
fn a_caption_is_a_title_and_a_detail() {
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.encode(png(4));
    let image = sheprd_chat_protocol::Image::new("image/png", data).unwrap();
    let chat = Chat::default();
    let sent = chat
        .picture(
            sheprd_chat_protocol::Author::Agent,
            &image,
            Some("Variant A\nMatches the buttons"),
            None,
            1,
            0,
        )
        .unwrap();
    assert_eq!(sent.title.as_deref(), Some("Variant A"));
    assert_eq!(sent.detail.as_deref(), Some("Matches the buttons"));
    let received = chat
        .picture(
            sheprd_chat_protocol::Author::User,
            &image,
            None,
            Some("\u{1f4ce} shot.png\n\n  The list flickers \nsecond"),
            1,
            0,
        )
        .unwrap();
    assert_eq!(received.author, Author::User);
    assert_eq!(received.title.as_deref(), Some("The list flickers"));
}
