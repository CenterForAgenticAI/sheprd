//! The Issues list's scope tabs, and issues ranked by priority labels such
//! as `hp:P0`.
use super::*;
use crate::orchestrator::{
    Error,
    view::{list::Empty, scope::Scope},
};
use std::sync::Arc;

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
