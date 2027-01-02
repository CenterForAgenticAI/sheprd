//! Settings > Commit signing: its place in the sidebar, the choice to
//! confirm commits, and the one key agents sign with.
use super::remote_control::draw;
use super::*;
use gpui::{px, size};

#[test]
fn commit_signing_is_a_pane_after_the_vault() {
    assert!(Section::CommitSigning.is_pane_root());
    assert_eq!(Section::CommitSigning.name(), "commit-signing");
    let at = |pane| Pane::ALL.iter().position(|one| *one == pane);
    assert_eq!(at(Pane::CommitSigning), at(Pane::Vault).map(|at| at + 1));
    let found = catalog::search("signing key");
    assert!(
        found
            .iter()
            .any(|&i| catalog::CATALOG[i].section == Section::CommitSigning)
    );
}

fn page(cx: &mut TestAppContext) -> (Entity<SettingsWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update_in(cx, |view, window, cx| {
        view.select_section(Section::CommitSigning, window, cx)
    });
    cx.simulate_resize(size(px(960.), px(2400.)));
    cx.run_until_parked();
    draw(cx);
    (view, cx)
}

/// Create, then the GitHub row and this computer's; Remove asks by a second
/// click, and one computer's does not.
#[cfg(unix)]
#[gpui::test]
fn the_commit_signing_key_is_made_copied_and_removed(cx: &mut TestAppContext) {
    use super::remote_control::click;
    use crate::commit_keys::{CommitKeys, HERE, State};
    use crate::control::protocol::signing::Approval;
    let dir = tempfile::tempdir().unwrap();
    let _carrier = crate::commit_keys::tests::install(cx, &dir.path().join("signing"));
    let (_view, cx) = page(cx);
    let here = |cx: &mut VisualTestContext| {
        let all = cx.update(|_, cx| CommitKeys::computers(cx));
        let here = all.into_iter().find(|computer| computer.id == HERE);
        here.map(|computer| computer.state)
    };
    assert!(cx.debug_bounds("signing-computers").is_none());
    click(cx, "signing-create");
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("signing-computers").is_some());
    assert_eq!(here(cx), Some(State::Holds));
    let public = cx.update(|_, cx| CommitKeys::public(cx)).unwrap();
    click(cx, "signing-copy");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(public.as_str()));

    click(cx, "signing-mode-confirm-title");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| CommitKeys::approval(cx)), Approval::Ask);
    assert_eq!(cx.update(|_, cx| CommitKeys::public(cx)), Some(public));
    click(cx, "signing-mode-auto-title");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| CommitKeys::approval(cx)),
        Approval::AtOnce
    );

    click(cx, "signing-remove-from-here");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(here(cx), Some(State::Removed));
    click(cx, "signing-copy-to-here");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(here(cx), Some(State::Holds));

    click(cx, "signing-remove");
    cx.run_until_parked();
    assert!(cx.update(|_, cx| CommitKeys::public(cx)).is_some());
    click(cx, "signing-remove");
    cx.run_until_parked();
    draw(cx);
    assert!(cx.update(|_, cx| CommitKeys::public(cx)).is_none());
    assert!(cx.debug_bounds("signing-create").is_some());
    assert!(cx.debug_bounds("signing-computers").is_none());
}

/// Picking the phone changes nothing until the person confirms it, and asks
/// for a phone first where none signs yet.
#[cfg(unix)]
#[gpui::test]
fn signing_on_the_phone_takes_a_phone_and_a_second_click(cx: &mut TestAppContext) {
    use super::remote_control::click;
    use crate::commit_keys::{CommitKeys, tests};
    use crate::control::protocol::signing::Approval;
    let dir = tempfile::tempdir().unwrap();
    let _carrier = tests::install(cx, &dir.path().join("a"));
    let (_view, cx) = page(cx);
    let approval = |cx: &mut VisualTestContext| cx.update(|_, cx| CommitKeys::approval(cx));
    let press = |cx: &mut VisualTestContext, id: &'static str| {
        click(cx, id);
        cx.run_until_parked();
        draw(cx);
    };
    press(cx, "signing-create");
    assert!(cx.debug_bounds("signing-fingerprint").is_some());
    press(cx, "signing-mode-phone-title");
    assert!(cx.debug_bounds("signing-phone-setup").is_some());
    assert!(cx.debug_bounds("signing-phone-switch").is_none());
    press(cx, "signing-phone-cancel");
    assert!(cx.debug_bounds("signing-phone-setup").is_none());

    let _carrier = tests::install_with_phone(cx, &dir.path().join("a"), "iPhone");
    press(cx, "signing-mode-phone-title");
    assert_eq!(approval(cx), Approval::AtOnce);
    press(cx, "signing-phone-switch");
    assert_eq!(approval(cx), Approval::Phone);
    assert!(cx.update(|_, cx| CommitKeys::public(cx)).is_none());
    assert!(cx.debug_bounds("signing-device-0").is_some());
    assert!(cx.debug_bounds("signing-computers").is_some());
    assert!(cx.debug_bounds("signing-create").is_none());

    press(cx, "signing-mode-auto-title");
    assert_eq!(approval(cx), Approval::AtOnce);
    assert!(cx.debug_bounds("signing-create").is_some());
}

/// A second app beside the one that keeps the key offers no button.
#[gpui::test]
fn an_app_that_does_not_manage_the_key_says_so(cx: &mut TestAppContext) {
    let (_view, cx) = page(cx);
    assert!(cx.debug_bounds("signing-key").is_some());
    assert!(cx.debug_bounds("signing-create").is_none());
}

#[test]
fn a_computers_row_says_whether_it_may_have_the_key() {
    use crate::{
        commit_keys::{Computer, State},
        control::protocol::signing::{Approval, Protection},
        settings_window::pages::commit_signing::state_line,
    };
    let line = |state, kept, protection| {
        let computer = Computer {
            id: "a".into(),
            name: "a".into(),
            state,
            kept,
            protection,
            unasked: false,
        };
        state_line(&computer, Approval::AtOnce)
    };
    let old = line(State::Old, false, None);
    assert!(old.contains("sheprd-remote-control"));
    assert!(old.contains("unsigned"));
    let holds = line(State::Holds, true, Some(Protection::Tpm));
    assert_eq!(holds, "Has the key, sealed by its TPM.");
    let gone = line(State::Unreachable, true, None);
    assert_eq!(gone, "Cannot be reached. It may still have a key.");
    assert_eq!(line(State::Unreachable, false, None), "Cannot be reached.");
    assert!(line(State::Unprotected, false, None).contains("unsigned"));
    assert!(line(State::New, false, None).contains("after you made the key"));
}
