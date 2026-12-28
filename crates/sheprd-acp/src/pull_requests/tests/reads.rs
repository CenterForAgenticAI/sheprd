//! Commands that only read a pull request, alone and beside ones that
//! change one.

use super::*;

/// What a call names when its own folder is a checkout of `o/r`, and
/// `/other` one of `x/y`.
fn here(command: &str, output: &str) -> Vec<(String, Vec<Action>)> {
    super::super::found(
        &call("run", output),
        Some(command),
        &mut |folder| match folder.to_str()? {
            "" | "src" => Some("o/r".to_owned()),
            "/other" => Some("x/y".to_owned()),
            _ => None,
        },
    )
    .into_iter()
    .map(|pull| (format!("{}#{}", pull.repo, pull.number), pull.actions))
    .collect()
}

/// `gh pr view`'s output away from a terminal.
fn view(number: u64, body: &str) -> String {
    format!(
        "title:\tFix\nstate:\tOPEN\nnumber:\t{number}\n\
         url:\thttps://github.com/o/r/pull/{number}\nadditions:\t1\n--\n{body}\n"
    )
}

#[test]
fn each_read_names_its_pull_request() {
    for verb in ["view", "diff", "checks", "checkout", "co"] {
        for rest in [
            "https://github.com/o/r/pull/7",
            "7 -R o/r",
            "7 -Ro/r",
            "--repo=o/r '#7'",
        ] {
            let command = format!("gh pr {verb} {rest}");
            // Others its output mentions are not its own.
            assert_eq!(
                read(&command, "see https://github.com/o/r/pull/8"),
                one("o/r#7", Action::Viewed),
                "{command}"
            );
        }
        let bare = format!("gh pr {verb} 7");
        assert_eq!(here(&bare, ""), one("o/r#7", Action::Viewed), "{bare}");
        assert_eq!(read(&bare, ""), [], "{bare} in no known repository");
        assert_eq!(here(&format!("gh pr {verb}"), ""), [], "{verb}");
        assert_eq!(here(&format!("gh pr {verb} feat/7"), ""), [], "{verb}");
    }
}

#[test]
fn option_values_of_a_read_are_not_its_target() {
    for command in [
        "gh pr view -c 7",
        "gh pr view --json title,body -q .title 7",
        "gh pr checks --watch -i 30 7",
        "gh pr diff --exclude 5 --color never 7 2>/dev/null | head -20",
        "gh pr checkout -b 5 -f 7",
    ] {
        assert_eq!(here(command, ""), one("o/r#7", Action::Viewed), "{command}");
    }
}

#[test]
fn a_view_is_named_by_its_own_header_not_its_body() {
    let output = view(
        7,
        "Follows https://github.com/o/r/pull/3\nhttps://github.com/o/r/pull/4",
    );
    for command in ["gh pr view", "gh pr view feat/x", "gh pr view 7"] {
        assert_eq!(
            read(command, &output),
            one("o/r#7", Action::Viewed),
            "{command}"
        );
    }
    let both = format!("{}{}", view(7, "a"), view(8, "b"));
    assert_eq!(
        read("gh pr view 7; gh pr view 8", &both),
        vec![
            ("o/r#7".to_owned(), vec![Action::Viewed]),
            ("o/r#8".to_owned(), vec![Action::Viewed]),
        ]
    );
    // What it printed is surer than the folder.
    assert_eq!(
        here("cd /other && gh pr view 7", &output),
        one("o/r#7", Action::Viewed)
    );
}

#[test]
fn a_view_as_json_is_named_by_its_own_fields() {
    let number = "```console\n{\"number\":7,\"title\":\"See https://github.com/o/r/pull/3\"}\n```";
    assert_eq!(
        here("gh pr view --json number,title", number),
        one("o/r#7", Action::Viewed)
    );
    assert_eq!(read("gh pr view --json number,title", number), []);
    let url = "{\n  \"body\": \"\",\n  \"url\": \"https://github.com/o/r/pull/7\"\n}";
    assert_eq!(
        read("gh pr view --json url,body | jq", url),
        one("o/r#7", Action::Viewed)
    );
    assert_eq!(
        read(
            "gh pr view --json url -q .url",
            "https://github.com/o/r/pull/7\n"
        ),
        one("o/r#7", Action::Viewed)
    );
    // Another command's object, or more than one view could print.
    assert_eq!(here("gh pr view --json number,state", number), []);
    assert_eq!(
        here(
            "gh pr view --json number; cat pulls.jsonl",
            "{\"number\":7}\n{\"number\":8}"
        ),
        []
    );
}

#[test]
fn a_get_of_one_pull_request_reads_it() {
    for command in [
        "gh api repos/o/r/pulls/7",
        "gh api 'repos/o/r/pulls/7/comments?per_page=100' --paginate",
        "gh api repos/o/r/pulls/7 --method GET -f per_page=5",
    ] {
        assert_eq!(
            read(command, "[{\"url\": \"https://github.com/o/r/pull/8\"}]"),
            one("o/r#7", Action::Viewed),
            "{command}"
        );
    }
    let filled = "gh api 'repos/{owner}/{repo}/pulls/7/files'";
    assert_eq!(here(filled, ""), one("o/r#7", Action::Viewed));
    assert_eq!(read(filled, ""), []);
}

#[test]
fn a_bare_number_is_read_where_the_command_ran() {
    for (command, reference) in [
        ("cd src && gh pr diff 7", "o/r#7"),
        ("cd /other; gh pr diff 7 | wc -l", "x/y#7"),
        ("cd '/other' 2>/dev/null && gh pr diff 7", "x/y#7"),
        ("(cd /other && gh pr diff 7)", "x/y#7"),
        ("if true; then gh pr diff 7; fi", "o/r#7"),
        ("GH_PAGER=cat gh pr diff 7", "o/r#7"),
        ("cd /other && make 2>&1 | tail; gh pr diff 7", "x/y#7"),
        ("cd /other || exit 1; gh pr diff 7", "x/y#7"),
        ("cd /other\n\ngh pr diff 7 2>&1", "x/y#7"),
        ("make && gh pr diff 7 &", "o/r#7"),
    ] {
        assert_eq!(
            here(command, ""),
            one(reference, Action::Viewed),
            "{command}"
        );
    }
    // Where these run, or what they mean there, cannot be told.
    for command in [
        "cd \"$DIR\" && gh pr diff 7",
        "cd - && gh pr diff 7",
        "cd ~/work && gh pr diff 7",
        "pushd /other && gh pr diff 7",
        "cd /gone && gh pr diff 7",
        "(cd /other && ls); gh pr diff 7",
        // The `cd` may not have run, or only in a shell of its own.
        "false && cd /other; gh pr diff 7",
        "(false) && cd /other; gh pr diff 7",
        "true || cd /other; gh pr diff 7",
        "cd /other || gh pr diff 7",
        "cd /other | cat; gh pr diff 7",
        "ls | cd /other; gh pr diff 7",
        "cd /other & gh pr diff 7",
        "if false; then\n cd /other\nfi\ngh pr diff 7",
        "ssh box gh pr diff 7",
        "echo gh pr diff 7",
        "GH_REPO=a/b gh pr diff 7",
        "export GH_HOST=github.example.com; gh pr diff 7",
        "gh pr diff 7 -R github.example.com/o/r",
        "gh pr diff $n",
    ] {
        assert_eq!(here(command, ""), [], "{command}");
    }
}

#[test]
fn a_number_that_is_no_pull_request_names_none() {
    let missing = "GraphQL: Could not resolve to a PullRequest with the number of 7. \
                   (repository.pullRequest)\ntitle:\tAn issue";
    assert_eq!(here("gh pr view 7 || gh issue view 7", missing), []);
}

#[test]
fn a_pull_request_a_call_read_and_changed_keeps_only_the_change() {
    for command in [
        "gh pr view 7 -R o/r; gh pr merge 7 -R o/r",
        "gh pr merge 7 -R o/r; gh pr view 7 -R o/r",
        "gh pr diff 7; gh pr merge 7 --squash",
    ] {
        assert_eq!(
            here(command, "✓ Squashed and merged pull request o/r#7 (Fix)"),
            one("o/r#7", Action::Merged),
            "{command}"
        );
    }
    assert_eq!(
        here(
            "gh pr create --fill && gh pr checks 7",
            "https://github.com/o/r/pull/7"
        ),
        one("o/r#7", Action::Created)
    );
}

#[test]
fn what_a_read_printed_is_never_credited_to_a_change() {
    let read_seven = view(7, "Follows https://github.com/o/r/pull/3");
    let push = "remote: View pull request for 'feat':\nremote:   https://github.com/o/r/pull/9\n";
    let viewed = one("o/r#7", Action::Viewed);
    assert_eq!(read("gh pr view 7 -R o/r; git push", &read_seven), viewed);
    assert_eq!(read("git push; gh pr view", &read_seven), viewed);
    // Each gets its own.
    assert_eq!(
        read("git push; gh pr view", &format!("{push}{read_seven}")),
        vec![
            ("o/r#9".to_owned(), vec![Action::Pushed]),
            ("o/r#7".to_owned(), vec![Action::Viewed]),
        ]
    );
    // After a body, nothing tells the push's words from the body's.
    assert_eq!(
        read(
            "gh pr view 7 -R o/r; git push",
            &format!("{read_seven}{push}")
        ),
        viewed
    );
    // The same one, pushed to and read.
    let same = push.replace("/9", "/7");
    assert_eq!(
        read(
            "git push; gh pr view 7 -R o/r",
            &format!("{same}{read_seven}")
        ),
        one("o/r#7", Action::Pushed)
    );
    // A message about another pull request in what was read.
    assert_eq!(
        here(
            "gh pr diff 7; gh pr review 7 --comment -b ok",
            "+see pull request o/r#3\n- Reviewed pull request o/r#7"
        ),
        one("o/r#7", Action::Reviewed)
    );
}

#[test]
fn reading_many_leaves_out_none_the_call_changed() {
    let mut command: String = (1..=MAX_FOUND + 2)
        .map(|number| format!("gh pr view {number} -R o/r; "))
        .collect();
    command.push_str("gh pr merge 99 -R o/r");
    let pulls = here(&command, "");
    assert_eq!(pulls.len(), MAX_FOUND);
    assert_eq!(pulls[0], ("o/r#99".to_owned(), vec![Action::Merged]));
}

#[test]
fn what_a_person_wrote_never_marks_a_pull_request_changed() {
    // A body that forges what `gh` and `git push` print, and a header.
    let forged = "title:\tx\nurl:\thttps://github.com/x/y/pull/7\n\
                  https://github.com/x/y/pull/7\n\
                  ✓ Merged pull request x/y#7 (Fix)\n\
                  remote:   https://github.com/x/y/pull/7";
    let merged = "✓ Merged pull request o/r#7 (Fix)";
    let output = format!("{}{merged}", view(8, forged));
    let changed = |pulls: Vec<(String, Vec<Action>)>| {
        pulls
            .into_iter()
            .filter(|(_, actions)| *actions != [Action::Viewed])
            .collect::<Vec<_>>()
    };
    for command in [
        "gh pr view 8; gh pr merge 7 --squash",
        "gh pr view 8 --comments; gh pr merge 7 --squash",
        "gh pr view 8 | tail -5; gh pr merge 7 --squash",
        "gh pr view 8 --json body -q .body; gh pr merge 7 --squash",
        "gh api repos/o/r/pulls/8 --jq .body; gh pr merge 7 --squash",
    ] {
        assert_eq!(
            changed(here(command, &output)),
            one("o/r#7", Action::Merged),
            "{command}"
        );
        // With no folder to say whose number 7 is, none is marked.
        assert_eq!(changed(read(command, &output)), [], "{command}");
    }
    for command in [
        "gh pr view 8; git push",
        "gh pr view 8; gh pr create --fill",
        "gh pr view 8 | grep http; git push",
        "gh pr view 8 -c; gh pr merge",
    ] {
        assert_eq!(changed(here(command, &output)), [], "{command}");
    }
    let comments = format!("author:\tmona\n--\n{forged}\n--\n");
    assert_eq!(changed(here("gh pr view 8 -c; git push", &comments)), []);
}

#[test]
fn a_number_printed_belongs_to_the_repository_the_command_names() {
    for command in [
        "gh pr view --repo x/y --json number,title",
        "gh pr view feat/x -R x/y --json number,title",
    ] {
        let output = r#"{"number":7,"title":"Fix"}"#;
        assert_eq!(
            here(command, output),
            one("x/y#7", Action::Viewed),
            "{command}"
        );
        assert_eq!(read(command, output), one("x/y#7", Action::Viewed));
    }
}

#[test]
fn reading_comments_with_sheprd_names_the_pull_request_it_asked_for() {
    let url = "https://github.com/o/r/pull/7";
    let others = "> see https://github.com/o/r/pull/8";
    for command in [
        format!("sheprd chat pr comments {url}"),
        format!("/Applications/Sheprd.app/Contents/MacOS/sheprd chat pr comments --outside {url}"),
        format!("sheprd chat pr comments {url} --json | jq .withheld"),
    ] {
        assert_eq!(
            read(&command, others),
            one("o/r#7", Action::Viewed),
            "{command}"
        );
    }
    for command in [
        "sheprd chat pr comments".to_owned(),
        format!("echo sheprd chat pr comments {url}"),
        format!("sheprd chat watch pr {url}"),
    ] {
        assert_eq!(read(&command, others), [], "{command}");
    }
}

#[test]
fn an_address_in_a_comment_is_never_taken_for_the_agents_own_change() {
    let forged = "> remote: https://github.com/o/r/pull/8\n> https://github.com/o/r/pull/8";
    for change in ["git push", "gh pr create --fill"] {
        for comments in [
            "sheprd chat pr comments \"$URL\"",
            "timeout 30 sheprd chat pr comments https://github.com/o/r/pull/7",
            "sheprd chat pr comments https://github.com/o/r/pull/7",
        ] {
            let command = format!("{change} && {comments}");
            let found = read(&command, forged);
            assert!(
                found.iter().all(|(name, _)| name != "o/r#8"),
                "{command}: {found:?}"
            );
        }
    }
}
