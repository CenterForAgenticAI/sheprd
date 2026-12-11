use super::*;
use crate::sidebar::search::Pull;

fn held(number: u64, title: &str) -> Pull {
    Pull {
        number,
        title: title.into(),
    }
}

#[test]
fn a_pull_requests_number_finds_the_space_that_holds_it_first() {
    let snapshot = snapshot(6);
    let pulls = Pulls::from([
        ("w4".to_owned(), vec![held(2206, "Add analytics")]),
        ("w5".to_owned(), vec![held(220, ""), held(17, "Fix #2206")]),
    ]);
    let [mut local, studio] = devices(&snapshot);
    local.pulls = &pulls;
    for query in ["2206", "#2206", "PR 2206", "pr#2206", " PR #2206 "] {
        let hits = search(query, &[studio.clone(), local.clone()]);
        assert_eq!(hits[0].kind, Kind::PullRequest, "{query}");
        assert_eq!(hits[0].text, "#2206 Add analytics");
        assert_eq!(&hits[0].text[hits[0].range.clone()], "#2206");
        assert_eq!(hits[0].context, "MacBook Pro · sidebar-child");
        assert_eq!(
            hits[0].target,
            Target::Workspace {
                endpoint: "local".into(),
                workspace: "w4".into(),
            }
        );
        // A number matches numbers, never a title that mentions it.
        assert_eq!(
            hits.iter()
                .filter(|hit| hit.kind == Kind::PullRequest)
                .count(),
            1,
            "{query}"
        );
    }
    // As it is typed, each number it could become shows.
    let typed = search("22", &[local.clone(), studio.clone()]);
    let texts: Vec<_> = typed.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["#2206 Add analytics", "#220"]);
}

#[test]
fn a_pull_requests_title_matches_after_names_and_branches() {
    let snapshot = snapshot(6);
    let pulls = Pulls::from([("w4".to_owned(), vec![held(9, "Sidebar: add ANALYTICS")])]);
    let [mut local, _] = devices(&snapshot);
    local.pulls = &pulls;
    let hits = search("analytics", &[local.clone()]);
    assert_eq!(hits.len(), 1);
    assert_eq!(&hits[0].text[hits[0].range.clone()], "ANALYTICS");
    let hits = search("sidebar", &[local]);
    assert_eq!(hits.last().unwrap().kind, Kind::PullRequest);
    assert_eq!(hits[0].kind, Kind::Worktree);
}
