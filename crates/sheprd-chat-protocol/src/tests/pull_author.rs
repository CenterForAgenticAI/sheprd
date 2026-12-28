use crate::PullAuthor;

fn of(kind: &str, login: &str, association: &str) -> PullAuthor {
    PullAuthor::of(Some(kind), Some(login), Some(association), Some("me"))
}

#[test]
fn people_the_project_let_in_are_trusted_and_strangers_are_not() {
    for association in ["OWNER", "MEMBER", "COLLABORATOR"] {
        let author = of("User", "ana", association);
        assert!(matches!(author, PullAuthor::Trusted(_)), "{association}");
    }
    // Whoever once had a commit merged is still a stranger.
    for association in [
        "CONTRIBUTOR",
        "FIRST_TIME_CONTRIBUTOR",
        "FIRST_TIMER",
        "MANNEQUIN",
        "NONE",
        "SOMETHING_NEW",
    ] {
        let author = of("User", "ana", association);
        assert_eq!(author, PullAuthor::Outside, "{association}");
    }
    let deleted = PullAuthor::of(None, None, Some("NONE"), None);
    assert_eq!(deleted, PullAuthor::Outside);
}

#[test]
fn a_bot_is_trusted_by_its_exact_account_alone() {
    let greptile = PullAuthor::Bot("Greptile");
    assert_eq!(of("Bot", "greptile-apps", "NONE"), greptile);
    assert_eq!(of("Bot", "greptile-apps[bot]", "NONE"), greptile);
    let rabbit = PullAuthor::Bot("CodeRabbit");
    assert_eq!(of("Bot", "coderabbitai", "NONE"), rabbit);
    // A person can take the name, and a workflow says what others wrote.
    assert_eq!(of("User", "greptile-apps", "NONE"), PullAuthor::Outside);
    assert_eq!(of("User", "coderabbitai", "NONE"), PullAuthor::Outside);
    for login in ["greptile-x", "github-actions", "vercel"] {
        assert_eq!(of("Bot", login, "COLLABORATOR"), PullAuthor::Outside);
    }
}

#[test]
fn only_a_person_is_the_signed_in_account() {
    assert_eq!(of("User", "me", "NONE"), PullAuthor::Own);
    assert_eq!(of("Bot", "me", "NONE"), PullAuthor::Outside);
}

#[test]
fn a_bot_is_not_trusted_after_an_outsider_in_its_thread() {
    let (bot, ana) = (
        PullAuthor::Bot("Codex"),
        PullAuthor::Trusted("a collaborator"),
    );
    let mut authors = [bot, ana, bot, PullAuthor::Outside, bot, ana];
    PullAuthor::in_thread(&mut authors, true);
    let outside = PullAuthor::Outside;
    assert_eq!(authors, [bot, ana, bot, outside, outside, ana]);
    // One from outside may be among those not read.
    let mut authors = [bot, ana];
    PullAuthor::in_thread(&mut authors, false);
    assert_eq!(authors, [outside, ana]);
}
