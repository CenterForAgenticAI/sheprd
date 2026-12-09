//! Where the dispatch dialog's extra instructions land in a prompt.
use super::*;
use crate::prompt::{Profile, Review, built_in, compose, compose_review};

const HEADING: &str = "Extra instructions from the person who dispatched you:";

#[test]
fn the_built_in_prompt_puts_extra_instructions_after_its_first_line() {
    let issue = item(&github(), "377", "Icons");
    let prompt = compose(&issue, None, "  Ask before adding a crate.\n");
    assert!(prompt.starts_with(&format!(
        "Implement this issue.\n\n{HEADING}\nAsk before adding a crate.\n\nProvider: github\n"
    )));
    // Not appended a second time after the issue's own text.
    assert!(prompt.ends_with("\nURL: https://github.com/sheprd-labs/sheprd/issues/377"));
    assert_eq!(prompt.matches("Ask before adding a crate.").count(), 1);
    // Without any, the paragraph and its heading are left out.
    for extra in ["", " \n "] {
        let plain = built_in(&issue, extra);
        assert!(!plain.contains(HEADING), "{extra:?}");
        assert!(plain.starts_with("Implement this issue.\n\nProvider: github\n"));
    }
}

#[test]
fn the_task_prompt_puts_extra_instructions_before_the_task() {
    let mut task = item(&beads(), "hg-7", "Fix it");
    task.identifier = "hg-7".into();
    let prompt = built_in(&task, "Run the slow tests too.");
    assert!(prompt.starts_with(&format!(
        "Work on this Beads task.\n\n{HEADING}\nRun the slow tests too.\n\nTask: hg-7\n"
    )));
    assert!(prompt.contains("`bd heartbeat hg-7`"));
    assert!(!built_in(&task, "").contains(HEADING));
}

#[test]
fn a_profile_can_place_extra_instructions_itself() {
    let issue = item(&github(), "377", "Icons");
    let profile = Profile {
        name: "mine".into(),
        template: "Fix #377.\n\nAlso:\n{{extra_instructions}}\n\nThen open a PR.".into(),
        review: Review::Append,
    };
    assert_eq!(
        compose(&issue, Some(&profile), "Use the fallback font."),
        "Fix #377.\n\nAlso:\nUse the fallback font.\n\nThen open a PR."
    );
    assert_eq!(
        compose(&issue, Some(&profile), ""),
        "Fix #377.\n\nThen open a PR."
    );
}

#[test]
fn extra_instructions_inside_an_issue_are_not_expanded() {
    let mut issue = item(&github(), "377", "{{ extra_instructions }}");
    issue.description = Some("{{ extra_instructions }}".into());
    let prompt = built_in(&issue, "Mine.");
    assert_eq!(prompt.matches("Mine.").count(), 1);
    assert_eq!(prompt.matches("{{ extra_instructions }}").count(), 2);
}

#[test]
fn a_replacing_review_profile_can_place_extra_instructions() {
    let mut found = item(&github(), "pr/369", "Keep the find bar");
    found.identifier = "#369".into();
    let pr = PullRequest {
        number: 369,
        additions: None,
        deletions: None,
        base_ref: "main".into(),
        head_ref: "feat/find".into(),
        base_sha: "a".repeat(40),
        head_sha: "b".repeat(40),
        head_repository: None,
    };
    let profile = Profile::parse(
        "mine".into(),
        "review: replace\nReview {{ pr_number }}. {{ extra_instructions }} Report only.",
    );
    assert_eq!(
        compose_review(&found, &pr, None, Some(&profile), "Focus on tests."),
        "Review 369. Focus on tests. Report only."
    );
}

#[test]
fn a_windows_profile_loses_only_its_extra_paragraph() {
    let issue = item(&github(), "377", "Icons");
    let profile = Profile::parse(
        "mine".into(),
        "Fix #377.\r\n\r\nAlso:\r\n{{ extra_instructions }}\r\n\r\nThen open a PR.\r\n",
    );
    assert_eq!(
        compose(&issue, Some(&profile), ""),
        "Fix #377.\r\n\r\nThen open a PR."
    );
    assert_eq!(
        compose(&issue, Some(&profile), "Be brief."),
        "Fix #377.\r\n\r\nAlso:\r\nBe brief.\r\n\r\nThen open a PR."
    );
}

#[test]
fn an_extra_paragraph_first_or_last_leaves_no_blank_lines_behind() {
    let issue = item(&github(), "377", "Icons");
    for (template, expected) in [
        ("{{ extra_instructions }}\n\n\nFix #377.\n", "Fix #377."),
        (
            "Fix #377.\n\nNotes:\n{{ extra_instructions }}\n",
            "Fix #377.",
        ),
        ("Only {{ extra_instructions }}", ""),
    ] {
        let profile = Profile {
            name: "mine".into(),
            template: template.into(),
            review: Review::Append,
        };
        assert_eq!(
            compose(&issue, Some(&profile), " "),
            expected,
            "{template:?}"
        );
    }
}
