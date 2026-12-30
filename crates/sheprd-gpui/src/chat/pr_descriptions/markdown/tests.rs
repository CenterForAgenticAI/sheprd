use super::*;

fn shot(src: &str) -> Shot {
    Shot {
        alt: String::new(),
        src: src.into(),
        width: None,
    }
}

#[test]
fn a_table_of_pictures_becomes_a_grid_under_its_titles() {
    let body = "## Screenshots\n\nSame rail.\n\n| Default | With `card_width` |\n| --- | --- |\n| ![one](https://e/a.png) | <img src=\"https://e/b.png\" width=\"300\" alt=\"two\"> |\n\n## Performance\n";
    let pieces = split(body);
    assert_eq!(
        pieces[0],
        Piece::Prose("## Screenshots\n\nSame rail.".into())
    );
    let Piece::Grid { head, rows } = &pieces[1] else {
        panic!("{pieces:?}");
    };
    assert_eq!(head, &["Default", "With card_width"]);
    assert_eq!(rows[0][0].shots[0].alt, "one");
    assert_eq!(rows[0][1].shots[0].src, "https://e/b.png");
    assert_eq!(rows[0][1].shots[0].width, Some(300.));
    assert_eq!(pieces[2], Piece::Prose("## Performance".into()));
    assert_eq!(sources(body), ["https://e/a.png", "https://e/b.png"]);
}

#[test]
fn pictures_leave_their_paragraph_and_plain_tables_stay_markdown() {
    let table = "| a | b |\n| --- | --- |\n| 1 | 2 |";
    let pieces = split(&format!("Before ![](x.png) after.\n\n{table}\n"));
    assert_eq!(pieces[0], Piece::Prose("Before  after.".into()));
    assert_eq!(
        pieces[1],
        Piece::Grid {
            head: Vec::new(),
            rows: vec![vec![Cell {
                shots: vec![shot("x.png")],
                text: String::new()
            }]]
        }
    );
    assert_eq!(pieces[2], Piece::Prose(table.into()));
}

#[test]
fn a_linked_picture_leaves_no_empty_link_and_comments_may_span_lines() {
    let body = "[![CI](https://e/badge.svg)](https://e/ci)\n\n<!--\nhidden\nlines\n-->\n\nShown";
    let pieces = split(body);
    assert!(matches!(&pieces[0], Piece::Grid { .. }), "{pieces:?}");
    assert_eq!(pieces[1], Piece::Prose("Shown".into()));
    assert_eq!(pieces.len(), 2);
}

#[test]
fn html_leaves_its_text_and_comments_go() {
    let body = "<!-- template -->\n\n<details>\n<summary>Logs</summary>\n\nA `Vec<T>` here.\n\n</details>\n\nx < y and Vec<T>\n";
    let prose: Vec<_> = split(body)
        .into_iter()
        .map(|piece| match piece {
            Piece::Prose(text) => text,
            Piece::Grid { .. } => panic!("no pictures"),
        })
        .collect();
    let prose = prose.join("\n");
    assert!(prose.contains("**Logs**"), "{prose}");
    assert!(prose.contains("A `Vec<T>` here."), "{prose}");
    assert!(prose.contains("Vec<T>\n") || prose.ends_with("Vec<T>"));
    assert!(!prose.contains("template") && !prose.contains("details"));
}

#[test]
fn the_lead_is_the_first_prose_not_a_heading_or_picture() {
    assert_eq!(
        lead("## Summary\n\n![x](a.png)\n\nA 60 px `rail`\nis narrow.\n\nMore.").as_deref(),
        Some("A 60 px rail is narrow.")
    );
    assert_eq!(
        lead("## Changes\n\n- First thing\n- Second\n").as_deref(),
        Some("First thing")
    );
    assert_eq!(lead("## Only a heading"), None);
    assert_eq!(lead(""), None);
}

#[test]
fn pictures_are_bounded_and_unclosed_tags_end() {
    let many: String = (0..40).map(|n| format!("![](p{n}.png)\n\n")).collect();
    assert_eq!(sources(&many).len(), MAX_PICTURES);
    // Neither may loop or panic, whatever the text holds.
    for body in [
        "<img src=",
        "<!-- never closed",
        "<img src='é",
        "|a|\n|-|\n|![|",
    ] {
        split(body);
        lead(body);
    }
}

#[test]
fn a_hostile_body_of_nested_folds_takes_no_stack_and_keeps_its_text() {
    // GitHub's limit, all opening tags, on less stack than any thread has.
    let nested = "<summary>".repeat(7_200) + "end";
    let unclosed = "<".repeat(65_000);
    let pieces = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut shots = Vec::new();
            assert_eq!(html(&unclosed, &mut shots), unclosed);
            split(&nested)
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(pieces, [Piece::Prose("**end**".into())]);
}

#[test]
fn each_fold_has_its_title_with_the_tags_inside_gone() {
    let mut shots = Vec::new();
    let text = html(
        "<SUMMARY><b>One</b> <img src=\"a.png\"></SUMMARY>x<summary>Two</summary>y</summary>",
        &mut shots,
    );
    assert_eq!(text, "\n\n**One**\n\nx\n\n**Two**\n\ny");
    assert_eq!(shots, [shot("a.png")]);
}

#[test]
fn a_reference_link_keeps_where_it_leads_in_every_piece() {
    let body = "See [the guide][docs] and [docs].\n\n![](a.png)\n\nMore in [Docs][].\n\nPlain.\n\n[docs]: https://example.com/a?b=1&c=2 \"Title\"\n";
    let pieces = split(body);
    let to = "]: <https://example.com/a?b=1&amp;c=2>";
    let Piece::Prose(first) = &pieces[0] else {
        panic!("{pieces:?}");
    };
    let Piece::Prose(last) = &pieces[2] else {
        panic!("{pieces:?}");
    };
    assert_eq!(
        *first,
        format!("See [the guide][docs] and [docs].\n\n[docs{to}")
    );
    assert_eq!(*last, format!("More in [Docs][].\n\nPlain.\n\n[Docs{to}"));
}

#[test]
fn a_cell_beside_a_picture_keeps_its_links() {
    let body = "| Run | Shot |\n| --- | --- |\n| [results](https://e/r) and **x** \\| `y` | [![a](a.png)](https://e/a) |\n| [log][l] | - 5 % |\n\n[l]: https://e/log\n";
    let Piece::Grid { head, rows } = &split(body)[0] else {
        panic!("a grid");
    };
    assert_eq!(head, &["Run", "Shot"]);
    assert_eq!(rows[0][0].text, "[results](https://e/r) and **x** | `y`");
    assert_eq!(
        rows[0][1].text, "",
        "the link around a picture goes with it"
    );
    assert_eq!(rows[0][1].shots.len(), 1);
    assert_eq!(rows[1][0].text, "[log][l]\n\n[l]: <https://e/log>");
    assert_eq!(rows[1][1].text, "\\- 5 %");
}

#[test]
fn a_huge_table_with_a_picture_stays_markdown() {
    let row = "| a | ![](p.png) |\n";
    let body = format!("| x | y |\n| - | - |\n{}", row.repeat(MAX_CELLS));
    let pieces = split(&body);
    assert!(matches!(&pieces[0], Piece::Prose(_)));
    let shots: usize = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Grid { rows, .. } => rows.iter().flatten().map(|cell| cell.shots.len()).sum(),
            Piece::Prose(_) => 0,
        })
        .sum();
    assert_eq!(shots, MAX_PICTURES);
}

#[test]
fn one_long_link_used_in_every_row_does_not_multiply() {
    // The parser stops resolving references once they add up to about the
    // body's own size, before a cell or a piece copies where they lead.
    let long = format!("[l]: https://e/{}\n", "x".repeat(30_000));
    let rows = "|[a][l]|\n".repeat(3_800);
    for body in [
        format!("|a|\n|-|\n{rows}\n{long}"),
        format!("|a|\n|-|\n|![](p.png)|\n{rows}\n{long}"),
        format!("{}\n{long}", "[a][l]\n\n".repeat(4_300)),
    ] {
        let resolved: usize = Parser::new_ext(&body, options())
            .filter_map(|event| match event {
                Event::Start(Tag::Link { dest_url, .. }) => Some(dest_url.len()),
                _ => None,
            })
            .sum();
        assert!(resolved <= 2 * body.len(), "{resolved}");
        let kept: usize = split(&body)
            .iter()
            .map(|piece| match piece {
                Piece::Prose(text) => text.len(),
                Piece::Grid { rows, .. } => rows.iter().flatten().map(|cell| cell.text.len()).sum(),
            })
            .sum();
        assert!(kept <= 2 * body.len(), "{kept}");
    }
}
