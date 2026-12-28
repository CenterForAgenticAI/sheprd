use crate::run_step::{MAX_LINE, RunStep, merges, parse, valid_line};

#[test]
fn a_suggestion_ending_in_a_prompted_command_runs_it() {
    assert_eq!(
        parse("Merge PR #830 `$ gh pr merge 830 --merge`"),
        Some(RunStep {
            label: "Merge PR #830",
            line: "gh pr merge 830 --merge",
        })
    );
    for words in [
        "Commit and open a PR",
        "Run `cargo test`",
        "Set the price to $ 5",
        "`$ ls`",
        "Empty `$ `",
        "Run `$ ls` and tell me",
        "Two `$ ls` `$ rm x`",
        "Hidden `$ ls \u{202e}x`",
    ] {
        assert_eq!(parse(words), None, "{words}");
    }
}

#[test]
fn a_line_is_one_bounded_line_that_shows_as_written() {
    assert!(valid_line("echo '`date`' | tee log"));
    assert!(!valid_line("  "));
    assert!(!valid_line("ls\nrm x"));
    assert!(!valid_line("ls\u{200b}"));
    assert!(!valid_line(&"x".repeat(MAX_LINE + 1)));
}

#[test]
fn labels_that_only_merge_name_their_pull_request() {
    for label in [
        "Merge PR #830",
        "merge #830",
        "Merge the PR #830",
        "Merge pull request #830",
    ] {
        assert_eq!(merges(label), Some(830), "{label}");
    }
    for label in [
        "Merge main",
        "Merge #830 and release",
        "Merge 830",
        "Merge #",
    ] {
        assert_eq!(merges(label), None, "{label}");
    }
}
