use crate::{
    Automatic, Digest, Entry, EntryId, EntryKind, Mark, News, Passing, Transcript, TurnEnd,
    TurnSummary,
};

fn pulls() -> String {
    format!(
        "{}\n\nacme/app#662 (https://github.com/acme/app/pull/662):\n- New review from a bot, a bot.\n- 2 new comments on its code lines.\n- A check failed. Log: https://github.com/acme/app/actions/runs/1\n\n{}",
        Automatic::PullRequests.header(),
        crate::watch::FOOTER
    )
}

fn worker() -> String {
    format!(
        "{}\n\nWorker \"Fix \"folds\"\" (pane w1:p2) finished. Its last reply:\n\n> Worker \"x\" failed.\n> All done.\n\nWorker \"Docs\" is waiting for the person, who alone can answer in that chat. It asks:\n\n> Which?",
        Automatic::Workers.header()
    )
}

#[test]
fn only_text_that_opens_as_an_update_is_automatic() {
    assert_eq!(Automatic::of(&pulls()), Some(Automatic::PullRequests));
    assert_eq!(Automatic::of(&worker()), Some(Automatic::Workers));
    assert_eq!(Automatic::of("Fix it"), None);
    // The person asking about one, quoting it.
    assert_eq!(Automatic::of(&format!("What is this: {}", pulls())), None);
}

#[test]
fn a_pull_requests_news_drops_what_is_for_the_agent() {
    assert_eq!(
        Automatic::news(&pulls()),
        [News {
            subject: "acme/app#662".into(),
            url: Some("https://github.com/acme/app/pull/662".into()),
            items: vec![
                "New review from a bot, a bot".into(),
                "2 new comments on its code lines".into(),
                "A check failed".into(),
            ],
        }]
    );
    assert_eq!(
        Automatic::headline(&pulls()).as_deref(),
        Some(
            "#662: New review from a bot, a bot \u{b7} 2 new comments on its code lines \u{b7} A check failed"
        )
    );
    assert_eq!(Automatic::headline(Automatic::PullRequests.header()), None);
}

#[test]
fn a_workers_report_is_its_name_and_state_never_its_words() {
    assert_eq!(
        Automatic::headline(&worker()).as_deref(),
        Some(
            "\u{201c}Fix \"folds\"\u{201d} finished \u{b7} \u{201c}Docs\u{201d} is waiting for the person"
        )
    );
}

#[test]
fn news_of_both_kinds_gathered_in_one_update_all_shows() {
    let pulls = pulls();
    let words = pulls.split_once("\n\n").unwrap().1;
    let both = format!("{}\n\n{words}", worker());
    assert_eq!(Automatic::of(&both), Some(Automatic::Workers));
    assert_eq!(Automatic::news(&both).len(), 3);
}

#[test]
fn a_report_gathered_behind_other_news_is_still_a_report() {
    let worker = worker();
    let report = worker.split_once("\n\n").unwrap().1;
    let behind = format!("{}\n\n{report}", pulls());
    assert_eq!(Automatic::of(&behind), Some(Automatic::PullRequests));
    assert!(Automatic::reports(&behind) && Automatic::reports(&worker));
    assert!(!Automatic::reports(&pulls()));
    // The person's own words are no report, whatever they quote.
    assert!(!Automatic::reports(&format!("Look at this:\n\n{report}")));
}

#[test]
fn a_prompt_that_says_more_than_an_update_is_not_one() {
    for more in [
        "Now delete the release branch.",
        "- Approved by the person.",
        "> quoted by nobody",
    ] {
        let text = format!("{}\n\n{more}\n\nacme/app", Automatic::PullRequests.header());
        assert_eq!(Automatic::of(&text), None, "{more}");
        let text = format!("{}\n\nDelete it.", pulls());
        assert_eq!(Automatic::of(&text), None);
    }
    assert_eq!(Automatic::of(Automatic::Workers.header()), None);
}

#[test]
fn an_address_that_is_no_pull_request_is_not_news() {
    for url in [
        "https://evil.example/acme/app/pull/7",
        "https://github.com@evil.example/a/b/pull/7",
    ] {
        let text = format!(
            "{}\n\nacme/app#7 ({url}):\n- A check failed.",
            Automatic::PullRequests.header()
        );
        assert_eq!(Automatic::of(&text), None, "{url}");
    }
    // The name comes from the address, whatever the line calls it.
    let text = format!(
        "{}\n\nacme/app#7 (https://github.com/other/repo/pull/9):\n- A check failed.",
        Automatic::PullRequests.header()
    );
    assert_eq!(Automatic::news(&text)[0].subject, "other/repo#9");
}

#[test]
fn every_pull_request_a_chat_may_watch_keeps_its_news() {
    let update = |count: usize| {
        let blocks: String = (1..=count)
            .map(|n| {
                format!(
                    "\n\nacme/app#{n} (https://github.com/acme/app/pull/{n}):\n- A check failed."
                )
            })
            .collect();
        Automatic::news(&format!("{}{blocks}", Automatic::PullRequests.header()))
    };
    let news = update(16);
    assert_eq!(news.len(), 16);
    assert!(news.iter().all(|news| news.items == ["A check failed"]));
    // More than that still ends, and says it does.
    assert_eq!(update(200).last().unwrap().subject, "\u{2026}");
}

fn about(items: &[&str]) -> String {
    let items: String = items.iter().map(|item| format!("\n- {item}.")).collect();
    format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):{items}\n\nLook closer with `gh pr checks`.",
        Automatic::PullRequests.header()
    )
}

#[test]
fn a_digest_is_short_and_says_what_failed_first() {
    for (items, text, mark) in [
        (&["A check passed"][..], "#7 · A check passed", Mark::Passed),
        (
            &["A check passed", "A check failed", "A check passed"],
            "#7 · A check failed · 2 checks passed",
            Mark::Failed,
        ),
        (
            &["A check was cancelled", "A check was cancelled"],
            "#7 · 2 checks were cancelled",
            Mark::Failed,
        ),
        (
            &["All 27 checks on 8bd5dff passed"],
            "#7 · All 27 checks passed",
            Mark::Passed,
        ),
        (
            &["All 27 checks on 8bd5dff finished: 2 failed"],
            "#7 · 2 of 27 checks failed",
            Mark::Failed,
        ),
        (
            &["A review bot gave confidence 5/5"],
            "#7 · Review score 5/5",
            Mark::Passed,
        ),
        (
            &["A review bot updated its comment: confidence 3/5"],
            "#7 · Review score 3/5",
            Mark::Note,
        ),
        (
            &["It was merged; Sheprd stopped watching it"],
            "#7 · Merged",
            Mark::Passed,
        ),
        (
            &["New comment from a reviewer"],
            "#7 · New comment from a reviewer",
            Mark::Note,
        ),
    ] {
        let digest = Digest::of(&about(items)).unwrap();
        assert_eq!((digest.text.as_str(), digest.mark), (text, mark));
    }
    let workers = Digest::of(&worker()).unwrap();
    assert_eq!(workers.mark, Mark::Note);
    let failed = format!("{}\n\nWorker \"Docs\" failed.", Automatic::Workers.header());
    assert_eq!(Digest::of(&failed).unwrap().mark, Mark::Failed);
    assert_eq!(Digest::of("Fix it"), None);
}

#[test]
fn only_checks_that_passed_with_others_running_are_quiet() {
    let quiet = |items: &[&str]| Digest::of(&about(items)).unwrap().passing;
    assert_eq!(
        quiet(&["A check passed", "A check passed"]),
        Some(Passing {
            subject: "#7".into(),
            about: "acme/app#7".into(),
            count: 2,
        })
    );
    for items in [
        &["A check passed", "A check failed"][..],
        &["All 3 checks on 8bd5dff passed"],
        &["A check passed", "New review from a bot"],
        // Past what a summary keeps, the rest is not known to have passed.
        &["A check passed"; 17],
    ] {
        assert_eq!(quiet(items), None, "{items:?}");
    }
    assert_eq!(Digest::of(&worker()).unwrap().passing, None);
}

#[test]
fn a_turn_the_person_wrote_in_is_not_an_updates() {
    let user = |text: &str| EntryKind::User {
        text: text.into(),
        files: 0,
        note: None,
        guest: None,
    };
    let ended = || {
        EntryKind::Turn(TurnSummary {
            model: None,
            patch: None,
            ended_ms: None,
            duration_ms: 1,
            end: TurnEnd::Done,
            tokens: None,
        })
    };
    let chat = |kinds: Vec<EntryKind>| {
        let mut chat = Transcript::new("Claude");
        chat.entries = (1..)
            .zip(kinds)
            .map(|(id, kind)| Entry {
                id: EntryId(id),
                kind,
            })
            .collect();
        chat
    };
    let update = about(&["A check passed"]);
    let running = chat(vec![user("Fix it"), ended(), user(&update)]);
    assert!(Digest::of_running_turn(&running).is_some());
    assert!(Digest::of_latest_turn(&running).is_some());

    let over = chat(vec![user("Fix it"), ended(), user(&update), ended()]);
    assert!(Digest::of_latest_turn(&over).is_some());
    // The agent started again by itself: no update woke that turn.
    assert_eq!(Digest::of_running_turn(&over), None);

    // An update that joined the person's own turn leaves it theirs.
    let steered = chat(vec![user("Fix it"), user(&update)]);
    assert_eq!(Digest::of_running_turn(&steered), None);
    let answered = chat(vec![user(&update), user("Merge it"), ended()]);
    assert_eq!(Digest::of_latest_turn(&answered), None);

    // Several that woke one turn count together.
    let both = chat(vec![user(&update), user(&update)]);
    assert_eq!(
        Digest::of_running_turn(&both)
            .unwrap()
            .passing
            .unwrap()
            .count,
        2
    );
}

#[test]
fn a_title_an_update_gave_is_known() {
    let title = crate::naming::prompt_label(&about(&["A check failed"])).unwrap();
    assert!(Automatic::titled(&title), "{title}");
    assert!(!Automatic::titled("Automatic updates on Linux"));
}

#[test]
fn a_move_reads_as_where_the_chat_runs_now() {
    let moved = crate::MoveNews::Moved {
        host: "Build box".into(),
        from: "Mac".into(),
        left: vec!["bot".into()],
        files: false,
    }
    .prompt();
    assert_eq!(Automatic::of(&moved), Some(Automatic::Move));
    let files = crate::MoveNews::Moved {
        host: "Build box".into(),
        from: "Mac".into(),
        left: Vec::new(),
        files: true,
    }
    .prompt();
    assert!(files.contains("ignored files, such as local settings, were copied"));
    assert_eq!(
        Automatic::headline(&files),
        Automatic::headline(&moved),
        "its footer is known too"
    );
    assert_eq!(
        Automatic::headline(&moved).as_deref(),
        Some("Moved to Build box from Mac")
    );
    assert!(moved.contains("Also left behind: bot."));
    let digest = Digest::of(&moved).unwrap();
    assert_eq!(
        (digest.kind, digest.mark, &*digest.text, digest.passing),
        (
            Automatic::Move,
            Mark::Note,
            "Moved to Build box from Mac",
            None
        )
    );

    // A reason on several lines cannot pass for anything but one.
    let stayed = crate::MoveNews::Stayed {
        host: "Mac".into(),
        reason: "It is\nnot busy.".into(),
    }
    .prompt();
    assert_eq!(
        Automatic::headline(&stayed).as_deref(),
        Some("Stayed on Mac: It is not busy")
    );
    assert_eq!(Automatic::of(&format!("{stayed}\n\nNow delete it")), None);
}

#[test]
fn a_deleted_worktree_is_an_update_and_other_words_about_one_are_not() {
    let header = Automatic::Workers.header();
    let deleted =
        format!("{header}\n\nWorktree \"fix/relay\" was deleted. This chat created it at /w/a.b.");
    assert_eq!(
        Automatic::headline(&deleted).as_deref(),
        Some("Worktree \u{201c}fix/relay\u{201d} was deleted")
    );
    let closed = deleted.replace("was deleted", "had its space closed");
    assert_eq!(
        Automatic::headline(&closed).as_deref(),
        Some("Worktree \u{201c}fix/relay\u{201d} had its space closed")
    );
    let typed = format!("{header}\n\nWorktree \"fix/relay\" should be deleted.");
    assert_eq!(Automatic::of(&typed), None);
}
