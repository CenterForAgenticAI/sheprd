use crate::next_step::{MAX_NEXT_CHARS, next_line, offered};

#[test]
fn a_next_line_holds_its_trimmed_suggestion() {
    assert_eq!(
        next_line("::next Commit and open a PR"),
        Some("Commit and open a PR")
    );
    assert_eq!(next_line("   ::next\t Run it  \n"), Some("Run it"));
    assert_eq!(next_line("::next"), Some(""));
    assert_eq!(next_line("::next   "), Some(""));
}

#[test]
fn anything_else_is_not_one() {
    for line in [
        "::nextish",
        "::nexts Commit",
        "    ::next Commit",
        "\t::next Commit",
        " \t::next Commit",
        "say ::next Commit",
        ":::next Commit",
        "::Next Commit",
    ] {
        assert_eq!(next_line(line), None, "{line:?}");
    }
}

#[test]
fn only_a_suggestion_of_one_to_the_most_characters_is_offered() {
    assert_eq!(offered(""), None);
    let most = "é".repeat(MAX_NEXT_CHARS);
    assert_eq!(offered(&most), Some(most.as_str()));
    assert_eq!(offered(&"é".repeat(MAX_NEXT_CHARS + 1)), None);
}
