use super::*;
use crate::{
    browser::Location, core_terminals::panes::Panes, sidebar::layout_tests::fixture_window,
    worktree_landing::Remembered,
};
use sheprd_backend::TerminalId;

const ALL: Availability = Availability {
    herdr: true,
    core: true,
    tmux: true,
};

#[test]
fn explicit_backend_wins_when_available_and_fails_when_not() {
    assert_eq!(
        pick(
            Some(TerminalBackend::Tmux),
            Some(TerminalBackend::Herdr),
            Counts {
                herdr: 5,
                core: 0,
                tmux: 0,
            },
            Some(TerminalBackend::Herdr),
            TerminalBackend::Herdr,
            ALL,
        ),
        Some(TerminalBackend::Tmux)
    );
    assert_eq!(
        pick(
            Some(TerminalBackend::Tmux),
            Some(TerminalBackend::Core),
            Counts::default(),
            None,
            TerminalBackend::Core,
            Availability {
                herdr: true,
                core: true,
                tmux: false,
            },
        ),
        None
    );
}

#[test]
fn last_used_wins_over_most_used_when_available() {
    assert_eq!(
        pick(
            None,
            Some(TerminalBackend::Tmux),
            Counts {
                herdr: 4,
                core: 1,
                tmux: 0,
            },
            Some(TerminalBackend::Herdr),
            TerminalBackend::Core,
            ALL,
        ),
        Some(TerminalBackend::Tmux)
    );
    // When the last-used backend is unavailable on this host, fall through to
    // the most-used available backend.
    assert_eq!(
        pick(
            None,
            Some(TerminalBackend::Herdr),
            Counts {
                herdr: 10,
                core: 2,
                tmux: 5,
            },
            None,
            TerminalBackend::Core,
            Availability {
                herdr: false,
                core: true,
                tmux: true,
            },
        ),
        Some(TerminalBackend::Tmux)
    );
}

#[test]
fn most_used_wins_without_last_and_breaks_ties_predictably() {
    assert_eq!(
        pick(
            None,
            None,
            Counts {
                herdr: 1,
                core: 4,
                tmux: 2,
            },
            Some(TerminalBackend::Herdr),
            TerminalBackend::Herdr,
            ALL,
        ),
        Some(TerminalBackend::Core)
    );
    assert_eq!(
        pick(
            None,
            None,
            Counts {
                herdr: 1,
                core: 1,
                tmux: 3,
            },
            Some(TerminalBackend::Herdr),
            TerminalBackend::Core,
            ALL,
        ),
        Some(TerminalBackend::Tmux)
    );
    // Tie between Herdr 1 and Herdr 2 breaks in favor of caller's workspace.
    assert_eq!(
        pick(
            None,
            None,
            Counts {
                herdr: 2,
                core: 2,
                tmux: 0,
            },
            Some(TerminalBackend::Herdr),
            TerminalBackend::Core,
            ALL,
        ),
        Some(TerminalBackend::Herdr)
    );
    // Without a matching caller, tie breaks in favor of configured setting.
    assert_eq!(
        pick(
            None,
            None,
            Counts {
                herdr: 2,
                core: 0,
                tmux: 2,
            },
            None,
            TerminalBackend::Tmux,
            ALL,
        ),
        Some(TerminalBackend::Tmux)
    );
}

#[test]
fn empty_counts_fall_back_to_configured_then_available() {
    assert_eq!(
        pick(
            None,
            None,
            Counts::default(),
            None,
            TerminalBackend::Core,
            ALL,
        ),
        Some(TerminalBackend::Core)
    );
    assert_eq!(
        pick(
            None,
            None,
            Counts::default(),
            None,
            TerminalBackend::Herdr,
            Availability {
                herdr: false,
                core: true,
                tmux: false,
            },
        ),
        Some(TerminalBackend::Core)
    );
    assert_eq!(
        pick(
            None,
            None,
            Counts::default(),
            None,
            TerminalBackend::Core,
            Availability {
                herdr: false,
                core: false,
                tmux: false,
            },
        ),
        None
    );
}

#[gpui::test]
fn counts_open_spaces_across_herdr_core_and_tmux(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            // Open two tmux spaces and one Herdr 2 space.
            let t_core = TerminalId::new("c1").unwrap();
            view.open_kept_workspace(
                Some("core"),
                std::path::Path::new("/src/core"),
                Location::core_terminal(Panes::single(t_core), false),
                window,
                cx,
            )
            .unwrap();
            let t_tmux_1 = TerminalId::new("tmux-00000000-0000-4000-8000-000000000001").unwrap();
            let t_tmux_2 = TerminalId::new("tmux-00000000-0000-4000-8000-000000000002").unwrap();
            view.open_kept_workspace(
                Some("tmux-1"),
                std::path::Path::new("/src/tmux1"),
                Location::core_terminal(Panes::single(t_tmux_1), false),
                window,
                cx,
            )
            .unwrap();
            view.open_kept_workspace(
                Some("tmux-2"),
                std::path::Path::new("/src/tmux2"),
                Location::core_terminal(Panes::single(t_tmux_2), false),
                window,
                cx,
            )
            .unwrap();

            let counts = view.space_backend_counts(0, cx);
            assert_eq!(
                counts,
                Counts {
                    herdr: 0,
                    core: 1,
                    tmux: 2,
                }
            );
            let expected = if cfg!(feature = "tmux") {
                TerminalBackend::Tmux
            } else {
                TerminalBackend::Core
            };
            assert_eq!(view.space_backend_for(0, None, None, cx), Some(expected));

            // Remembering Herdr 2 overrides the most-used count.
            Remembered::record_space_backend(TerminalBackend::Core, cx);
            assert_eq!(
                view.space_backend_for(0, None, None, cx),
                Some(TerminalBackend::Core)
            );
        });
    });
}
