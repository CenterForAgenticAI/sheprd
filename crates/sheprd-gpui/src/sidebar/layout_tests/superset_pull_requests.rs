use super::*;
use crate::{
    config::{ChangeCounts, LayoutMode},
    git::{Counted, Status},
};
use gpui::{Hsla, rgb};

/// Unselected Superset rows show their pull request number in its state color
/// and keep both pull-request and local change counts inked rather than muted.
#[gpui::test]
fn superset_unselected_rows_show_colored_pr_number_and_counts(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let input = crate::pull_request::Input {
            checkout: None,
            repo_key: Some(REPO_KEY.into()),
            branch: "worktree/sidebar-child".into(),
        };
        let now = std::time::Instant::now();
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.number = 1938;
        pr.state = crate::pull_request::State::Merged;
        pr.additions = 234;
        pr.deletions = 567;
        view.seed_pr(input.clone(), pr, now);
        view.git.seed_counts(
            input,
            Counted {
                lines: Status {
                    additions: 42,
                    deletions: 1730,
                    untracked: 0,
                },
                dirty: true,
            },
            now,
        );
        view.config.layout.mode = LayoutMode::Superset;
        view.sidebar_width = Some(280.);
        view
    });
    cx.simulate_resize(size(px(800.), px(900.)));
    cx.run_until_parked();

    let (expected_pr, expected_add, expected_del, muted) = view.read_with(cx, |view, _| {
        let theme = &view.theme;
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.state = crate::pull_request::State::Merged;
        (
            Hsla::from(rgb(crate::pull_request::color(&pr, theme))),
            Hsla::from(rgb(theme.ink(theme.palette[2]))),
            Hsla::from(rgb(theme.ink(theme.palette[1]))),
            Hsla::from(rgb(theme.muted)),
        )
    });

    // Pull-request counts mode on an unselected child row (w0 is focused, w4 is not).
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        cx.default_global::<TextColors>().0.clear();
        full_draw(window, cx).clear(cx);
        let probes = &cx.global::<TextProbes>().0;
        let colors = &cx.global::<TextColors>().0;
        for text in ["#1938", "+234", "-567"] {
            assert!(probes.contains_key(text), "missing {text}");
        }
        assert_eq!(colors.get("#1938"), Some(&expected_pr));
        assert_eq!(colors.get("+234"), Some(&expected_add));
        assert_eq!(colors.get("-567"), Some(&expected_del));
        assert_ne!(colors.get("+234"), Some(&muted));
        assert_ne!(colors.get("-567"), Some(&muted));
    });

    let row = cx.debug_bounds("row-sidebar-child").unwrap();
    let name = cx.debug_bounds("name-sidebar-child").unwrap();
    let number = cx.debug_bounds("pr-sidebar-child").unwrap();
    let counts = cx.debug_bounds("counts-sidebar-child").unwrap();
    assert!(name.right() <= number.left(), "{name:?} {number:?}");
    assert!(number.right() <= counts.left(), "{number:?} {counts:?}");
    assert!(counts.right() <= row.right(), "{counts:?} {row:?}");

    // Local change counts keep their green/red ink on the same unselected row.
    view.update(cx, |view, cx| {
        view.config.sidebar_style.change_counts = ChangeCounts::Local;
        cx.notify();
    });
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        cx.default_global::<TextColors>().0.clear();
        window.refresh();
        full_draw(window, cx).clear(cx);
        let colors = &cx.global::<TextColors>().0;
        assert_eq!(colors.get("#1938"), Some(&expected_pr));
        assert_eq!(colors.get("+42"), Some(&expected_add));
        assert_eq!(colors.get("-1730"), Some(&expected_del));
        assert_ne!(colors.get("+42"), Some(&muted));
        assert_ne!(colors.get("-1730"), Some(&muted));
    });
}

/// Long Superset row names ellipsize before the PR number gives way.
#[gpui::test]
fn superset_keeps_pr_number_whole_on_long_names(cx: &mut gpui::TestAppContext) {
    let long = "sidebar-child-with-a-name-far-too-long-for-any-narrow-sidebar";
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut snap = snapshot(6);
        snap.workspaces[4].label = long.into();
        snap.workspaces[4].custom_label = true;
        view.live.snapshot = Some(Arc::new(snap));
        let input = crate::pull_request::Input {
            checkout: None,
            repo_key: Some(REPO_KEY.into()),
            branch: "worktree/sidebar-child".into(),
        };
        let now = std::time::Instant::now();
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.number = 1234;
        view.seed_pr(input, pr, now);
        view.config.layout.mode = LayoutMode::Superset;
        view.sidebar_width = Some(200.);
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        full_draw(window, cx).clear(cx);
        assert!(cx.global::<TextProbes>().0.contains_key("#1234"));
    });

    let row = cx
        .debug_bounds("row-sidebar-child-with-a-name-far-too-long-for-any-narrow-sidebar")
        .unwrap();
    let name = cx
        .debug_bounds("name-sidebar-child-with-a-name-far-too-long-for-any-narrow-sidebar")
        .unwrap();
    let number = cx
        .debug_bounds("pr-sidebar-child-with-a-name-far-too-long-for-any-narrow-sidebar")
        .unwrap();
    assert!(name.right() <= number.left(), "{name:?} {number:?}");
    assert!(number.right() <= row.right(), "{number:?} {row:?}");
    let small_glyph = cx.update(|_, cx| {
        let font = &view.read(cx).config.sidebar;
        let small = (font.size * 0.8).round();
        crate::sidebar::glyph_width(font) * small / font.size
    });
    assert!(
        number.size.width >= px((5. * small_glyph).floor()),
        "{number:?}"
    );
}

/// Closed folders in Superset still show a clickable merged PR badge in its
/// state color without reopening the folder.
#[gpui::test]
fn superset_closed_folder_keeps_clickable_pr_link(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let url = "https://github.com/org/repo/pull/1742";
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.config.layout.mode = LayoutMode::Superset;
            if let Some(snapshot) = view.live.snapshot.as_mut() {
                Arc::make_mut(snapshot).workspaces.truncate(1);
            }
        });
        let scope = crate::browser::scope(&view.read(cx).endpoints[0]);
        let workspace = sheprd_session::Workspace {
            ahead_behind: None,
            branch: Some("worktree/memory".into()),
            cwd: std::env::temp_dir()
                .join("sheprd-superset-closed-memory")
                .to_string_lossy()
                .into_owned(),
            custom_label: true,
            id: "w_closed".into(),
            keeper: sheprd_session::Keeper::Herdr1,
            label: "memory".into(),
            status: AgentStatus::Idle,
            tabs: Vec::new(),
            tokens: Vec::new(),
            worktree: Some(sheprd_session::Worktree {
                key: "/repo/.git".into(),
                label: "repo".into(),
                linked: true,
            }),
        };
        let saved_pr = crate::pull_request::SavedPullRequest {
            number: 1742,
            url: url.into(),
            title: "feat(memory): keep merged PR link".into(),
            state: crate::pull_request::State::Merged,
            is_draft: false,
            head_ref_name: "worktree/memory".into(),
            base_ref_name: "main".into(),
            additions: 120,
            deletions: 14,
            changed_files: 4,
        };
        crate::browser::Store::update(cx, |store| {
            store.remember_closed_project(&scope, "boot", &workspace, Some(saved_pr));
        });
        view.update(cx, |_, cx| cx.notify());
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        cx.default_global::<TextColors>().0.clear();
        full_draw(window, cx).clear(cx);
        assert!(cx.global::<TextProbes>().0.contains_key("#1742"));
    });
    let pr_link = cx.debug_bounds("pr-link-memory").unwrap().center();
    cx.simulate_click(pr_link, Default::default());
    assert_eq!(cx.opened_url().as_deref(), Some(url));
    // A hosted layout's button for the same row opens it too.
    cx.update(|window, cx| {
        cx.open_url("about:blank");
        view.update(cx, |view, cx| {
            // A closed project is listed under an id of its own.
            let sessions = view.sidebar_sessions(0, cx);
            let rows = &sessions.merged().workspaces;
            let row = rows.iter().find(|row| row.label == "memory").unwrap();
            let workspace = row.id.clone();
            view.hosted_action(
                crate::sidebar::hosted::Action::OpenPullRequest {
                    endpoint: None,
                    workspace,
                },
                window,
                cx,
            );
        });
    });
    assert_eq!(cx.opened_url().as_deref(), Some(url));
}
