use super::*;
use crate::overview::{Sections, filter};

#[test]
fn a_pull_requests_number_finds_its_row_however_it_is_typed() {
    let held = Row {
        pr: Some(Pr {
            number: 2206,
            checks: None,
        }),
        ..row("claude", State::Working)
    };
    let sections = |query: &str| {
        let mut sections = Sections {
            working: vec![held.clone(), row("codex", State::Working)],
            ..Sections::default()
        };
        sections.only_matching(&filter::words(query));
        sections.working.len()
    };
    for query in ["2206", "#2206", "PR 2206", "pr #2206", "PR#22"] {
        assert_eq!(sections(query), 1, "{query}");
    }
    for query in ["#2206 claude", "claude PR 2206"] {
        assert_eq!(sections(query), 1, "{query}");
    }
    assert_eq!(sections("#2206 codex"), 0);
    assert_eq!(sections("2207"), 0);
    assert_eq!(sections("codex"), 1);
}
