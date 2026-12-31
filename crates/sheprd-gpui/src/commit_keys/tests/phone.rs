//! The person signs on their phone: no computer keeps the shared key.
use super::*;

/// As when a phone that signs is paired with `name`.
fn pair(fake: &Fake, name: &str) {
    let dir = fake.root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(commit_key::DEVICES), "{}").unwrap();
}

#[gpui::test]
fn the_shared_key_leaves_every_computer(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["dated", "none", "one"]);
    act(cx, CommitKeys::create);
    pair(&fake, "me@one");
    act(cx, |cx| CommitKeys::choose(cx, Approval::Phone));
    for name in ["app", HERE, "me@dated", "me@none", "me@one"] {
        assert!(!fake.signs(name), "{name}");
    }
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), None);
    let rows = [
        // It cannot ask a phone, so its commits are only unsigned.
        row("dated", State::Old, false),
        row("none", State::Phoneless, false),
        row("one", State::Phone, false),
    ];
    assert_eq!(listed(cx), rows);
    // One that joins later is told as well, though it never had a key.
    fleet(cx, &["new"]);
    assert_eq!(approval(&fake, "me@new"), Some(Approval::Phone));

    assert_eq!(
        cx.update(CommitKeys::create_unless_made),
        Err(NotFirst::Phone)
    );
    fake.offered();
    act(cx, CommitKeys::check);
    assert!(fake.offered().is_empty(), "said once");

    // Back to a shared key: a new one.
    act(cx, |cx| CommitKeys::choose(cx, Approval::AtOnce));
    assert_eq!(approval(&fake, "me@new"), Some(Approval::AtOnce));
    act(cx, CommitKeys::create);
    assert!(fake.signs(HERE) && fake.signs("me@new"));
}

#[gpui::test]
fn a_computer_out_of_reach_still_shows_that_it_can_sign(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    *fake.down.lock().unwrap() = true;
    act(cx, |cx| CommitKeys::choose(cx, Approval::Phone));
    let one = |cx: &mut TestAppContext| {
        let all = cx.update(|cx| CommitKeys::computers(cx));
        let one = all
            .into_iter()
            .find(|computer| computer.id == "one")
            .unwrap();
        (one.kept, one.unasked)
    };
    assert_eq!(one(cx), (true, true));
    *fake.down.lock().unwrap() = false;
    act(cx, CommitKeys::check);
    assert_eq!(one(cx), (false, false));
    assert!(!fake.signs("me@one"));
}

/// Chosen on the phone, it comes through this computer's own copy.
#[gpui::test]
fn chosen_on_the_phone_it_goes_everywhere(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    let now = crate::chat::now_ms();
    fake.store(HERE).choose(Approval::Phone, now).unwrap();
    act(cx, CommitKeys::follow_here);
    assert_eq!(chosen(cx), Approval::Phone);
    assert!(!fake.signs("app") && !fake.signs("me@one"));
}

/// Whatever runs on a host can edit its record. It takes the key from no
/// other computer, and cannot have them sign without the phone either.
#[gpui::test]
fn another_computer_neither_starts_nor_ends_it(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "two"]);
    act(cx, CommitKeys::create);
    let later = crate::chat::now_ms() + 60_000;
    fake.store("me@one").choose(Approval::Phone, later).unwrap();
    act(cx, CommitKeys::check);
    assert_eq!(chosen(cx), Approval::AtOnce);
    assert!(fake.signs(HERE) && fake.signs("me@two"));
    // Its own phone may have said so, and is heard of here in time.
    assert_eq!(approval(&fake, "me@one"), Some(Approval::Phone));
    assert_eq!(listed(cx)[0], row("one", State::Phoneless, false));

    // The person has the last word on it, though its clock is ahead.
    act(cx, |cx| CommitKeys::copy_to(cx, "one"));
    assert!(fake.signs("me@one"));

    // Saying so while it has a key does not spare it from a removal.
    let record = root.path().join("me@one").join(commit_key::RECORD);
    let text = std::fs::read_to_string(&record).unwrap();
    std::fs::write(&record, text.replace("at_once", "phone")).unwrap();
    act(cx, CommitKeys::remove);
    let held = fake.store("me@one").held().unwrap().unwrap();
    assert_eq!(held.key.public(), None);

    act(cx, |cx| CommitKeys::choose(cx, Approval::Phone));
    for loose in [Approval::Ask, Approval::AtOnce] {
        fake.store("me@two").choose(loose, later * 2).unwrap();
        act(cx, CommitKeys::check);
        assert_eq!(chosen(cx), Approval::Phone);
        assert_eq!(approval(&fake, "me@two"), Some(Approval::Phone));
    }
}

/// Whichever write the system would have run first.
#[gpui::test(iterations = 20)]
fn of_two_quick_choices_the_later_one_is_saved(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    act(cx, |cx| {
        CommitKeys::choose(cx, Approval::Phone);
        CommitKeys::choose(cx, Approval::AtOnce);
    });
    assert_eq!(chosen(cx), Approval::AtOnce);
    assert_eq!(approval(&fake, "app"), Some(Approval::AtOnce));
    act(cx, CommitKeys::create);
    assert!(fake.signs(HERE));
}

/// As when the system refused to delete it: the phone still is what signs
/// there, whatever this app has yet to hear.
#[gpui::test]
fn a_key_left_where_the_phone_signs_goes_and_the_phone_stays(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    let record = root.path().join("me@one").join(commit_key::RECORD);
    let mut held = fake.store("me@one").held().unwrap().unwrap();
    held.mode = CommitKeyMode {
        approval: Approval::Phone,
        updated_ms: crate::chat::now_ms(),
    };
    std::fs::write(&record, serde_json::to_vec(&held).unwrap()).unwrap();
    act(cx, CommitKeys::check);
    let held = fake.store("me@one").held().unwrap().unwrap();
    assert_eq!(held.key.public(), None);
    assert_eq!(held.mode.approval, Approval::Phone);
    assert_eq!(chosen(cx), Approval::AtOnce);
    assert!(fake.signs(HERE));
}

/// The person chose otherwise there, and made a key, before the offer came.
/// This app's clock is ahead.
#[gpui::test]
fn a_late_removal_leaves_a_key_made_since(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    let there = fake.store("me@one");
    let now = crate::chat::now_ms();
    let mut held = there.create("old", now).unwrap();
    held.mode = CommitKeyMode {
        approval: Approval::Phone,
        updated_ms: now,
    };
    let ours = CommitKeyHeld {
        updated_ms: now + 60_000,
        key: held.key.clone(),
        mode: CommitKeyMode::default(),
    };
    let standing = CommitKeyStanding {
        held: Some(held),
        can: Some(Protection::Keychain),
        confirms: true,
        phones: false,
    };
    let Next::Offer { offer, private } = plan::next(&ours, &mut Entry::default(), None, &standing)
    else {
        panic!("the key is to go");
    };
    assert!(!private);
    there.choose(Approval::AtOnce, now + 10).unwrap();
    let made = there.create("new", now + 20).unwrap();
    let after = there.take(&offer, now + 120_000).unwrap();
    assert_eq!(after.key, made.key);
    assert_eq!(after.mode.approval, Approval::AtOnce);
}
