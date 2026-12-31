use super::*;
use sheprd_client::link::ops::Protection;
use std::cell::{Cell, RefCell};

/// Keeps the seed in memory; `opens` and `safe` are what the system can do.
struct Memory {
    seed: RefCell<Option<String>>,
    opens: Cell<bool>,
    locked: Cell<bool>,
    safe: Cell<bool>,
}

impl Keeper for Memory {
    fn can(&self, _: &std::path::Path) -> Option<Protection> {
        self.safe.get().then_some(Protection::Tpm)
    }
    fn save(&self, _: &std::path::Path, seed: &SecretString) -> Result<Protection, keeper::Error> {
        *self.seed.borrow_mut() = Some(seed.expose_secret().to_owned());
        self.opens.set(true);
        Ok(Protection::Tpm)
    }
    fn read(&self, _: &std::path::Path) -> Result<Option<SecretString>, keeper::Error> {
        if self.locked.get() {
            return Err(keeper::Error::Locked);
        }
        if !self.opens.get() {
            return Err(keeper::Error::Sealing);
        }
        Ok(self.seed.borrow().clone().map(SecretString::from))
    }
    fn forget(&self, _: &std::path::Path) -> Result<(), keeper::Error> {
        *self.seed.borrow_mut() = None;
        Ok(())
    }
}

fn store(root: &tempfile::TempDir, name: &str, safe: bool) -> Store<Memory> {
    let keeper = Memory {
        seed: RefCell::default(),
        opens: Cell::new(true),
        locked: Cell::new(false),
        safe: Cell::new(safe),
    };
    Store::new(root.path().join(name), keeper)
}

fn offer(from: &Store<Memory>, with_seed: bool) -> CommitKeyOffer {
    let held = from.held().unwrap().unwrap();
    let seed = from.seed().unwrap().filter(|_| with_seed);
    CommitKeyOffer {
        updated_ms: held.updated_ms,
        public: held.key.public().map(str::to_owned),
        seed: seed.map(|seed| seed.expose_secret().to_owned()),
        mode: Some(held.mode),
    }
}

/// `ssh-keygen` itself checks the signature, and no file holds the seed.
#[test]
fn a_copy_signs_and_leaves_no_key_on_disk() {
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", true));
    let made = app.create("Sheprd agents", 10).unwrap();
    let public = made.key.public().unwrap().to_owned();
    assert!(public.starts_with("ssh-ed25519 ") && public.ends_with(" Sheprd agents"));
    let offered = offer(&app, true);
    let seed = offered.seed.clone().unwrap();
    assert!(!format!("{offered:?}").contains(&seed));
    assert_eq!(host.take(&offered, 20).unwrap(), made);

    let signed = host.sign(b"tree x\n").unwrap().unwrap();
    let file = |name: &str, text: &str| {
        let path = root.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let status = sheprd_client::new_command("ssh-keygen")
        .args(["-Y", "verify", "-n", "git", "-I", "me@example.com", "-f"])
        .arg(file("signers", &format!("me@example.com {public}\n")))
        .arg("-s")
        .arg(file("sig", &signed))
        .stdin(File::open(file("object", "tree x\n")).unwrap())
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    for dir in ["app", "host"] {
        for entry in std::fs::read_dir(root.path().join(dir)).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(&seed));
        }
    }
}

#[test]
fn a_computer_that_cannot_protect_it_keeps_only_the_public_half() {
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", false));
    app.create("a", 10).unwrap();
    // Even one sent by mistake is dropped.
    let held = host.take(&offer(&app, true), 20).unwrap();
    assert!(matches!(held.key, HeldKey::Known { .. }));
    assert!(host.seed().unwrap().is_none());
    assert_eq!(host.sign(b"x").unwrap(), None);
    // Once it can, the same key completes it.
    host.keeper.safe.set(true);
    let held = host.take(&offer(&app, true), 20).unwrap();
    assert_eq!(held.key.protection(), Some(Protection::Tpm));
    assert!(host.sign(b"x").unwrap().is_some());

    let bare = store(&root, "bare", false);
    assert!(matches!(bare.create("a", 1), Err(Error::Unprotected)));
}

#[test]
fn the_latest_change_wins_and_a_removal_clears_the_seed() {
    let root = tempfile::tempdir().unwrap();
    let [one, two, host] = ["one", "two", "host"].map(|name| store(&root, name, true));
    one.create("one", 10).unwrap();
    let second = two.create("two", 20).unwrap();
    assert_eq!(host.take(&offer(&two, true), 100).unwrap(), second);
    assert_eq!(host.take(&offer(&one, true), 100).unwrap(), second);
    two.remove(5).unwrap();
    let held = host.take(&offer(&two, false), 100).unwrap();
    assert_eq!(held.key, HeldKey::NONE);
    assert!(host.seed().unwrap().is_none());

    // A clock ahead cannot outlast later changes.
    let ahead = CommitKeyOffer {
        updated_ms: u64::MAX,
        public: offer(&one, false).public.clone(),
        seed: offer(&one, true).seed.clone(),
        mode: None,
    };
    assert_eq!(host.take(&ahead, 100).unwrap().updated_ms, 100);
}

#[test]
fn a_seed_that_no_longer_opens_is_offered_again() {
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", true));
    app.create("a", 10).unwrap();
    host.take(&offer(&app, true), 20).unwrap();
    host.keeper.opens.set(false);
    assert_eq!(host.standing().unwrap().held, None);
    host.take(&offer(&app, true), 20).unwrap();
    assert!(host.sign(b"x").unwrap().is_some());
}

/// It signs again once unlocked, with nothing sent anew.
#[test]
fn a_locked_keyring_still_holds_the_key() {
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", true));
    let made = app.create("a", 10).unwrap();
    host.take(&offer(&app, true), 20).unwrap();
    host.keeper.locked.set(true);
    assert_eq!(host.standing().unwrap().held, Some(made));
    assert!(host.sign(b"x").is_err());
    host.keeper.locked.set(false);
    assert!(host.sign(b"x").unwrap().is_some());
}

#[test]
fn only_a_matching_key_is_taken() {
    let root = tempfile::tempdir().unwrap();
    let [one, two, host] = ["one", "two", "host"].map(|name| store(&root, name, true));
    one.create("one", 10).unwrap();
    two.create("two", 10).unwrap();
    let good = offer(&one, true);
    let with = |public: Option<&str>, seed: Option<&str>| CommitKeyOffer {
        updated_ms: 10,
        public: public.map(str::to_owned),
        seed: seed.map(str::to_owned),
        mode: None,
    };
    let (public, seed) = (good.public.as_deref(), good.seed.as_deref());
    for bad in [
        with(offer(&two, false).public.as_deref(), seed),
        with(None, seed),
        with(public, Some("c2hvcnQ=")),
        with(Some("ssh-ed25519 AAAA\nx"), None),
        with(Some("ssh-rsa AAAA"), None),
    ] {
        assert!(matches!(host.take(&bad, 100), Err(Error::NotAKey)));
        assert_eq!(host.held().unwrap(), None);
    }
}

/// A change cut short after the seed was saved and before its record was.
#[test]
fn a_seed_its_record_does_not_name_is_never_used() {
    let root = tempfile::tempdir().unwrap();
    let [app, other, host] = ["app", "other", "host"].map(|name| store(&root, name, true));
    let made = app.create("a", 10).unwrap();
    other.create("b", 20).unwrap();
    host.take(&offer(&app, true), 100).unwrap();
    let stray = other.seed().unwrap().unwrap();
    host.keeper.save(&host.dir, &stray).unwrap();
    assert!(matches!(host.sign(b"x"), Err(Error::Mismatch)));
    assert_eq!(host.standing().unwrap().held, None);
    // So the app offers it again, and it signs with the key it names.
    assert_eq!(host.take(&offer(&app, true), 100).unwrap(), made);
    assert!(host.sign(b"x").unwrap().is_some());

    app.keeper.save(&app.dir, &stray).unwrap();
    assert!(matches!(app.seed(), Err(Error::Mismatch)));
    app.keeper.forget(&app.dir).unwrap();
    assert!(matches!(app.seed(), Err(Error::Mismatch)));
}

/// A computer's name ends the key, and may hold what reorders a line.
#[test]
fn a_key_is_named_in_plain_characters_only() {
    let root = tempfile::tempdir().unwrap();
    let [app, host] = ["app", "host"].map(|name| store(&root, name, true));
    let made = app.create("Zo\u{202e}\u{eb}\n's Mac", 10).unwrap();
    let public = made.key.public().unwrap().to_owned();
    assert!(public.ends_with(" Zo's Mac"), "{public}");
    assert_eq!(host.take(&offer(&app, true), 20).unwrap(), made);
    let mut odd = offer(&app, true);
    odd.updated_ms = 15;
    odd.public = Some(format!("{public}\u{202e}"));
    assert!(matches!(host.take(&odd, 20), Err(Error::NotAKey)));
}

/// The choice changes nothing about the key, outlives it, and the latest one
/// stands whichever way it came.
#[test]
fn the_latest_choice_to_confirm_stands() {
    use Approval::{Ask, AtOnce};
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", true));
    let approval = |store: &Store<Memory>| store.held().unwrap().unwrap().mode.approval;
    app.choose(Ask, 5).unwrap();
    assert_eq!(approval(&app), Ask, "before any key");
    app.create("a", 10).unwrap();
    assert_eq!(approval(&app), Ask);
    host.take(&offer(&app, true), 20).unwrap();
    assert_eq!(approval(&host), Ask);
    assert!(host.sign(b"x").unwrap().is_some());

    // Changed there since; the app's older choice loses.
    let there = host.choose(AtOnce, 25).unwrap().mode;
    host.take(&offer(&app, false), 30).unwrap();
    assert_eq!(approval(&host), AtOnce);
    assert!(host.sign(b"x").unwrap().is_some(), "the key stays");
    app.adopt(there, 40).unwrap();
    app.remove(40).unwrap();
    assert_eq!(approval(&app), AtOnce);
}

/// Once the person's phone signs, no computer keeps a key, gets one, or
/// makes one, whichever way the choice came.
#[test]
fn a_computer_whose_phone_signs_keeps_no_key() {
    use Approval::{AtOnce, Phone};
    let root = tempfile::tempdir().unwrap();
    let (app, host) = (store(&root, "app", true), store(&root, "host", true));
    app.create("a", 10).unwrap();
    let before = offer(&app, true);
    host.take(&before, 20).unwrap();
    let held = host.choose(Phone, 30).unwrap();
    assert_eq!((held.key, held.mode.approval), (HeldKey::NONE, Phone));
    assert!(host.seed().unwrap().is_none() && host.sign(b"x").unwrap().is_none());

    // Neither with an older choice, nor from a Sheprd that knows of none.
    assert_eq!(host.take(&before, 40).unwrap().key, HeldKey::NONE);
    let mut unaware = before.clone();
    unaware.mode = None;
    assert!(matches!(host.take(&unaware, 40), Err(Error::OnPhone)));
    assert!(matches!(host.create("b", 40), Err(Error::OnPhone)));
    assert!(host.keeper.seed.borrow().is_none());

    // Nor is one used that could not be deleted.
    let mut stuck = app.held().unwrap().unwrap();
    stuck.mode.approval = Phone;
    app.record(&stuck).unwrap();
    assert!(app.seed().unwrap().is_none() && app.sign(b"x").unwrap().is_none());

    host.choose(AtOnce, 50).unwrap();
    assert!(host.create("b", 50).unwrap().key.protection().is_some());
}

/// Made up, or from a clock ahead, a time never outlasts later choices.
#[test]
fn a_choice_from_the_future_counts_as_made_now() {
    use Approval::{Ask, AtOnce};
    let root = tempfile::tempdir().unwrap();
    let app = store(&root, "app", true);
    let forever = CommitKeyMode {
        approval: Ask,
        updated_ms: u64::MAX,
    };
    assert_eq!(app.adopt(forever, 10).unwrap().mode.updated_ms, 11);
    assert_eq!(app.choose(AtOnce, 10).unwrap().mode.approval, AtOnce);
    // Nor does one written into the record itself.
    let mut held = app.held().unwrap().unwrap();
    held.mode = forever;
    app.record(&held).unwrap();
    assert_eq!(app.choose(AtOnce, 20).unwrap().mode.approval, AtOnce);
}

#[test]
fn a_removal_from_everywhere_names_its_key() {
    let root = tempfile::tempdir().unwrap();
    let [app, other, bare] = ["app", "other", "bare"].map(|name| store(&root, name, true));
    let made = app.create("a", 10).unwrap();
    let key = made.key.public().unwrap();
    let theirs = other.create("b", 10).unwrap();
    assert_eq!(other.remove_everywhere(key, 20).unwrap(), theirs);
    assert!(other.sign(b"x").unwrap().is_some());

    let asked = HeldKey::Removed {
        everywhere: Some(key.to_owned()),
    };
    // Also where the key was taken away before, by itself.
    for store in [&app, &bare] {
        assert_eq!(store.remove_everywhere(key, 20).unwrap().key, asked);
        assert_eq!(store.held().unwrap().unwrap().key, asked);
        assert_eq!(store.sign(b"x").unwrap(), None);
    }
    assert!(matches!(
        app.remove_everywhere("x", 30),
        Err(Error::NotAKey)
    ));
}

/// A record from before there was a choice does not ask.
#[test]
fn an_older_record_still_reads() {
    let text = r#"{"updated_ms":1,"public":null,"protection":null}"#;
    let held: CommitKeyHeld = serde_json::from_str(text).unwrap();
    assert_eq!(
        (held.key, held.mode),
        (HeldKey::NONE, CommitKeyMode::default())
    );
    let text = r#"{"updated_ms":1,"public":"a","protection":"tpm","mode":{"approval":"ask","updated_ms":2}}"#;
    let held: CommitKeyHeld = serde_json::from_str(text).unwrap();
    assert_eq!(held.mode.approval, Approval::Ask);
    assert_eq!(serde_json::to_string(&held).unwrap(), text);
}
