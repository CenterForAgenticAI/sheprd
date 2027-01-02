use super::*;

#[test]
fn ordinary_markdown_keeps_hierarchy_lists_and_inline_semantics_without_visual_jobs() {
    let mut visuals = Visuals::default();
    let blocks = parse(
        "# Main\n\nParagraph with **bold**, *emphasis*, `code`, and ~~old~~ text.\n\n## Details\n\n- Parent\n  - Nested\n\n3. Third\n4. Fourth\n\n> Quote\n\nLast paragraph.",
        &mut visuals,
    ).unwrap();
    assert!(blocks.iter().all(|block| block.visuals().next().is_none()));
    let paragraphs: Vec<_> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph {
                kind,
                indent,
                content,
            } => Some((*kind, *indent, content)),
            _ => None,
        })
        .collect();
    assert_eq!(paragraphs[0].0, Kind::Heading(HeadingLevel::H1));
    assert_eq!(paragraphs[2].0, Kind::Heading(HeadingLevel::H2));
    assert_eq!((paragraphs[3].0, paragraphs[3].1), (Kind::Bullet, 0));
    assert_eq!((paragraphs[4].0, paragraphs[4].1), (Kind::Bullet, 1));
    assert!(
        paragraphs
            .iter()
            .any(|(kind, _, _)| *kind == Kind::Numbered(3))
    );
    assert!(
        paragraphs
            .iter()
            .any(|(kind, _, _)| *kind == Kind::Numbered(4))
    );
    assert!(paragraphs.iter().any(|(kind, _, _)| *kind == Kind::Quote));
    for (expected, field) in [("bold", 0), ("emphasis", 1), ("code", 2), ("old", 3)] {
        assert!(
            paragraphs[1]
                .2
                .iter()
                .any(|part| matches!(part, Inline::Text(text, style)
            if text == expected && [style.bold, style.italic, style.code, style.strike][field]))
        );
    }
}

#[test]
fn prose_links_accept_web_file_and_screen_targets_but_leave_unsafe_schemes_literal() {
    let blocks = parse(
        "[docs](https://example.org/docs) https://example.org/raw. `https://example.org/code` [bad](javascript:alert) [file](/tmp/x) [space](sheprd://workspace/wF9) [movie](sheprd://file/2593998d-e22d-4cb9-9784-ac478cb1e11f-film.mp4) sheprd://file/2593998d-e22d-4cb9-9784-ac478cb1e11f-Agents-report.txt. [app](herdr-remote://chat?id=1)",
        &mut Visuals::default(),
    ).unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    let links: Vec<_> = content
        .iter()
        .filter_map(|part| match part {
            Inline::Text(_, style) => style.link.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        [
            "https://example.org/docs",
            "https://example.org/raw",
            "/tmp/x",
            "sheprd://workspace/wF9",
            "sheprd://file/2593998d-e22d-4cb9-9784-ac478cb1e11f-film.mp4",
            "sheprd://file/2593998d-e22d-4cb9-9784-ac478cb1e11f-Agents-report.txt"
        ]
    );
    let visible = content
        .iter()
        .filter_map(|part| match part {
            Inline::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    assert!(visible.contains("file"));
    assert!(!visible.contains("[file](/tmp/x)"));
    assert!(visible.contains("[bad](javascript:alert)"));
    assert!(visible.contains("[app](herdr-remote://chat?id=1)"));
}

#[test]
fn inline_images_preserve_their_source_without_loading_or_linking() {
    let source = "See ![**plot**](plots/a.png) and ![remote](https://example.org/a.png).";
    let mut visuals = Visuals::default();
    let blocks = parse(source, &mut visuals).unwrap();
    assert!(blocks.iter().all(|block| block.visuals().next().is_none()));
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    let mut visible = String::new();
    for part in content {
        if let Inline::Text(text, style) = part {
            visible.push_str(text);
            assert!(style.link.is_none());
            assert!(!style.bold);
        }
    }
    assert_eq!(visible, source);
}

/// Each run of the only paragraph `text` parses to, with its style.
fn styled_runs(text: &str) -> Vec<(String, Style)> {
    let blocks = parse(text, &mut Visuals::default()).unwrap();
    let [Block::Paragraph { content, .. }] = &blocks[..] else {
        panic!("one paragraph: {text}")
    };
    content
        .iter()
        .map(|part| match part {
            Inline::Text(text, style) => (text.clone(), style.clone()),
            _ => panic!("only text: {text}"),
        })
        // An address that fills its token leaves empty runs around it.
        .filter(|(text, _)| !text.is_empty())
        .collect()
}

/// [`styled_runs`], with only each run's link.
fn linked_runs(text: &str) -> Vec<(String, Option<String>)> {
    styled_runs(text)
        .into_iter()
        .map(|(text, style)| (text, style.link))
        .collect()
}

#[test]
fn bare_addresses_with_direction_controls_stay_plain_after_filtering() {
    for prefix in ["https://example.org/", "sheprd://chat/"] {
        let source = format!("{prefix}a\u{202e}b");
        assert_eq!(linked_runs(&source), [(format!("{prefix}ab"), None)]);
    }
    let clean = "https://example.org/ab";
    assert_eq!(
        linked_runs(clean),
        [(clean.to_owned(), Some(clean.to_owned()))]
    );
}

#[test]
fn bare_addresses_keep_the_characters_markdown_uses_for_marks() {
    for url in [
        "https://x.com/PaoloAuletta_/status/2137196916286824947?I9=YozOUTctc3kXpXuvEbk&s=20",
        "https://example.com/_draft_/page",
        "https://example.com/__init__/a*b*c",
        "https://example.com/~~old~~/~user~/[x]",
        "https://example.com/?$top=1&a=$skip",
        "https://example.com/name_",
    ] {
        assert_eq!(
            linked_runs(&format!("seen at {url} today")),
            [
                ("seen at ".to_owned(), None),
                (url.to_owned(), Some(url.to_owned())),
                (" today".to_owned(), None),
            ]
        );
    }
}

#[test]
fn marks_around_a_bare_address_still_style_it() {
    let url = "https://example.com/a_/b";
    let snake = "https://example.com/a_b";
    for (text, address, bold, italic) in [
        (format!("**{url}**"), url, true, false),
        (format!("*{url}*"), url, false, true),
        (format!("_{snake}_"), snake, false, true),
    ] {
        let runs = styled_runs(&text);
        let [(shown, style)] = &runs[..] else {
            panic!("one run: {runs:?}")
        };
        assert_eq!(shown, address);
        assert_eq!(style.link.as_deref(), Some(address));
        assert_eq!((style.bold, style.italic), (bold, italic), "{text}");
    }
    let runs = styled_runs(&format!("[a_b_ {url}](https://herdr.dev) and *x*"));
    assert_eq!(runs[0].1.link.as_deref(), Some("https://herdr.dev/"));
    assert!(runs[1..].iter().all(|(_, style)| style.link.is_none()));
    let (last, style) = runs.last().unwrap();
    assert_eq!((last.as_str(), style.italic), ("x", true));
}

#[test]
fn an_address_ends_where_a_label_or_code_does() {
    for before in [
        "![https://example.com/](plot.png)",
        "[https://example.com/](https://herdr.dev)",
        "https://example.com/`code`",
    ] {
        let runs = styled_runs(&format!("{before}**bold**"));
        let (last, style) = runs.last().unwrap();
        assert_eq!((last.as_str(), style.bold), ("bold", true), "{before}");
    }
    // A mark put back as text at its start is put back at its end too.
    let shown: String = styled_runs("https://example.com/_a`b`c_/d")
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    assert_eq!(shown, "https://example.com/_ab".to_owned() + "c_/d");
}
