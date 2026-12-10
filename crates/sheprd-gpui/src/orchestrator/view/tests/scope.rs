//! The Issues list's scope tabs, and issues ranked by priority labels such
//! as `hp:P0`.
use super::*;
use crate::orchestrator::{
    Error, Repository,
    repo::{Remote, RepoInfo},
    view::{list::Empty, scope::Scope},
};
use std::{collections::HashSet, sync::Arc};

#[gpui::test]
fn scope_tabs_narrow_issues_ranked_by_their_priority_labels(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let mut mine = item(Provider::Github, "1", "Mine", "2026-10-04T00:00:00Z");
            mine.assignee = Some("ada, Penso".into());
            mine.labels = vec!["hp:imported".into(), "hp:P1".into()];
            let mut urgent = item(Provider::Github, "2", "Urgent", "2026-10-03T00:00:00Z");
            urgent.labels = vec!["hp:P0".into()];
            urgent.assignee = Some("ada".into());
            let mut loose = item(Provider::Github, "3", "Loose", "2026-10-02T00:00:00Z");
            loose.author = Some("ada".into());
            let keys: Vec<String> = [&mine, &urgent, &loose]
                .map(|item| item.key.canonical())
                .into();
            let repo = &mut view.repos[0];
            // Settled, so an empty list is not still loading.
            repo.snapshot.error = Some(Arc::new(Error::NoDataDirectory));
            repo.snapshot.items = Arc::new(vec![mine, urgent, loose]);
            view.tab = Tab::Issues;

            // Without an account, the tabs hide and everything is listed.
            view.refresh_rows();
            assert!(!view.scope_shown());
            assert_eq!(view.keys().len(), 3);

            // Unpicked, the tab opens on what is assigned to the account.
            view.repos[0].login = Some("penso".into());
            view.refresh_rows();
            assert_eq!(view.scope(), Scope::Assigned);
            assert_eq!(view.keys(), std::slice::from_ref(&keys[0]));
            // Assigned, opened (the fixture's author), unassigned, everyone.
            assert_eq!(view.scope_counts, [1, 2, 1, 3]);

            view.scope = Some(Scope::Unassigned);
            view.refresh_rows();
            assert_eq!(view.keys(), std::slice::from_ref(&keys[2]));

            // Everyone's issues: P0 first, then P1, then none.
            view.scope = Some(Scope::Everyone);
            view.refresh_rows();
            assert_eq!(view.keys(), [&*keys[1], &*keys[0], &*keys[2]]);
            let headings: Vec<Heading> = view
                .lines
                .iter()
                .filter_map(|line| match line {
                    Line::Heading { heading, .. } => Some(*heading),
                    Line::Row(_) => None,
                })
                .collect();
            assert_eq!(
                headings,
                [
                    Heading::Priority(Some(0)),
                    Heading::Priority(Some(1)),
                    Heading::Priority(None)
                ]
            );

            // Unpicked with nothing assigned, everyone's issues show.
            view.scope = None;
            view.repos[0].login = Some("grace".into());
            view.refresh_rows();
            assert_eq!(view.scope(), Scope::Everyone);
            assert_eq!(view.keys().len(), 3);

            // Picked, the scope stays and the list says nothing is assigned.
            view.scope = Some(Scope::Assigned);
            view.refresh_rows();
            assert!(view.keys().is_empty());
            assert_eq!(view.empty(), Empty::Filtered);

            // With nothing open at all, the list says so rather than blaming
            // the scope.
            view.repos[0].snapshot.items = Arc::default();
            view.refresh_rows();
            assert_eq!(view.empty(), Empty::Nothing);
        })
    });
}

/// A settled repository whose remote is on `provider`.
fn on_remote(view: &mut crate::orchestrator::view::OrchestratorView, provider: Provider) {
    let repo = &mut view.repos[0];
    repo.snapshot.error = Some(Arc::new(Error::NoDataDirectory));
    repo.snapshot.repo = Some(RepoInfo {
        repository: Repository::Local("/repo/.git".into()),
        main_root: "/repo".into(),
        beads: false,
        beads_root: None,
        remote: Some(Remote {
            name: "origin".into(),
            url: "https://example.test/penso/app".into(),
            source: source(provider),
        }),
    });
}

#[gpui::test]
fn an_assigned_child_under_a_folded_parent_is_counted_and_listed(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let parent = item(Provider::Beads, "hg-1", "Epic", "2026-10-02T00:00:00Z");
            let mut child = item(Provider::Beads, "hg-1.1", "Child", "2026-10-03T00:00:00Z");
            child.parent_id = Some("hg-1".into());
            child.assignee = Some("penso".into());
            let child_key = child.key.canonical();
            view.collapsed = HashSet::from([parent.key.canonical()]);
            let repo = &mut view.repos[0];
            repo.snapshot.error = Some(Arc::new(Error::NoDataDirectory));
            repo.snapshot.items = Arc::new(vec![parent, child]);
            repo.login = Some("penso".into());
            view.tab = Tab::Issues;
            view.scope = Some(Scope::Everyone);
            view.refresh_rows();
            // Folded, Everyone shows the parent alone.
            assert_eq!(view.keys().len(), 1);
            assert_eq!(view.scope_counts, [1, 2, 1, 2]);

            view.scope = Some(Scope::Assigned);
            view.refresh_rows();
            assert_eq!(view.keys(), [child_key]);
        })
    });
}

#[gpui::test]
fn gitlab_matches_the_username_its_token_signs_in_as(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            on_remote(view, Provider::Gitlab);
            let mut mine = item(Provider::Gitlab, "1", "Mine", "2026-10-02T00:00:00Z");
            mine.assignee = Some("ada, penso".into());
            let other = item(Provider::Gitlab, "2", "Other", "2026-10-03T00:00:00Z");
            let mine_key = mine.key.canonical();
            view.repos[0].snapshot.items = Arc::new(vec![mine, other]);
            view.tab = Tab::Issues;
            view.refresh_rows();
            // Until GitLab says whom the token is, there are no scopes.
            assert!(!view.scope_shown());
            assert_eq!(view.keys().len(), 2);

            view.repos[0].snapshot.viewer = Some("penso".into());
            view.refresh_rows();
            assert!(view.scope_shown());
            assert_eq!(view.keys(), [mine_key]);
        })
    });
}

#[gpui::test]
fn azure_matches_the_reader_by_identity_not_name(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            on_remote(view, Provider::Azure);
            let mut mine = item(Provider::Azure, "4", "Mine", "2026-10-02T00:00:00Z");
            mine.assignee = Some("Dev One".into());
            mine.author = Some("Dev Two".into());
            // A namesake's work item, created by the reader.
            let mut namesake = item(Provider::Azure, "9", "Namesake", "2026-10-03T00:00:00Z");
            namesake.assignee = Some("Dev One".into());
            namesake.author = Some("Dev Two".into());
            // A bead beside them goes by name: Azure DevOps's identities
            // are only its own items'.
            let mut bead = item(Provider::Beads, "hg-1", "Bead", "2026-10-01T00:00:00Z");
            bead.assignee = Some("Dev One".into());
            let (mine_key, namesake_key) = (mine.key.canonical(), namesake.key.canonical());
            let bead_key = bead.key.canonical();
            let repo = &mut view.repos[0];
            repo.snapshot.items = Arc::new(vec![mine, namesake, bead]);
            repo.snapshot.viewer = Some("Dev One".into());
            repo.snapshot.assigned = Arc::new(HashSet::from([mine_key.clone()]));
            repo.snapshot.authored = Arc::new(HashSet::from([namesake_key.clone()]));
            view.tab = Tab::Issues;
            view.refresh_rows();
            assert_eq!(view.keys(), [mine_key, bead_key]);
            assert_eq!(view.scope_counts, [2, 1, 0, 3]);

            view.scope = Some(Scope::Opened);
            view.refresh_rows();
            assert_eq!(view.keys(), [namesake_key]);
        })
    });
}

#[gpui::test]
fn a_scope_counts_an_issue_any_of_its_checkouts_puts_there(cx: &mut gpui::TestAppContext) {
    use crate::orchestrator::view::{RepoSpec, repo::Repo};
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let mut shared = item(Provider::Github, "1", "Shared", "2026-10-02T00:00:00Z");
            shared.assignee = Some("penso".into());
            let key = shared.key.canonical();
            let mut request = view.repos[0].request.clone();
            request.checkout.push_str("-twin");
            view.repos.push(Repo::start(RepoSpec {
                key: "twin".into(),
                host: "remote".into(),
                request,
            }));
            // The same repository read as another account first, then as
            // the one it is assigned to.
            for (repo, login) in view.repos.iter_mut().zip(["grace", "penso"]) {
                repo.snapshot.error = Some(Arc::new(Error::NoDataDirectory));
                repo.snapshot.items = Arc::new(vec![shared.clone()]);
                repo.login = Some(login.into());
            }
            view.tab = Tab::Issues;
            view.refresh_rows();
            assert_eq!(view.scope_counts[0], 1);
            assert_eq!(view.scope(), Scope::Assigned);
            assert_eq!(view.keys(), [key]);
        })
    });
}
