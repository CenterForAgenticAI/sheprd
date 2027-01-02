use super::*;
use gpui::TestAppContext;
use secrecy::SecretString;
use sheprd_client::link::ops::{Approval, Protection};
use sheprd_remote_control::control::commit_key::KeeperError;
use std::sync::Mutex;

mod phone;

/// Keeps seeds in memory by folder; a folder named `plain` protects none.
#[derive(Default)]
struct Memory(Mutex<HashMap<PathBuf, String>>);

impl Keeper for Memory {
    fn can(&self, dir: &Path) -> Option<Protection> {
        (!dir.ends_with("me@plain")).then_some(Protection::Tpm)
    }
    fn save(&self, dir: &Path, seed: &SecretString) -> Result<Protection, KeeperError> {
        let mut seeds = self.0.lock().unwrap();
        seeds.insert(dir.to_owned(), seed.expose_secret().to_owned());
        Ok(Protection::Tpm)
    }
    fn read(&self, dir: &Path) -> Result<Option<SecretString>, KeeperError> {
        Ok(self.0.lock().unwrap().get(dir).cloned().map(Into::into))
    }
    fn forget(&self, dir: &Path) -> Result<(), KeeperError> {
        self.0.lock().unwrap().remove(dir);
        Ok(())
    }
}

/// A folder for each computer under `root`, and every offer made.
struct Fake {
    root: PathBuf,
    keeper: Arc<dyn Keeper + Send + Sync>,
    offers: Mutex<Vec<(String, bool)>>,
    /// Those that take an offer and never answer.
    silent: Mutex<bool>,
    down: Mutex<bool>,
    devices: Mutex<Vec<Device>>,
}

impl Fake {
    fn name(to: Option<&ConnectTarget>) -> String {
        match to.and_then(ConnectTarget::remote_host) {
            Some(sheprd_client::RemoteHost::Ssh(name)) => name,
            _ => HERE.to_owned(),
        }
    }
    fn store(&self, name: &str) -> Original {
        Store::new(self.root.join(name), self.keeper.clone())
    }
    fn signs(&self, name: &str) -> bool {
        self.store(name).sign(b"x").unwrap().is_some()
    }
    /// The offers since last asked, by computer, and whether each was private.
    fn offered(&self) -> Vec<(String, bool)> {
        let mut offers = std::mem::take(&mut *self.offers.lock().unwrap());
        offers.sort();
        offers
    }
}

impl Carrier for Fake {
    fn standing(&self, to: Option<&ConnectTarget>) -> Result<CommitKeyStanding, link::Error> {
        let name = Self::name(to);
        if name == "me@old" || (*self.down.lock().unwrap() && name != HERE) {
            return Err(link::Error::TooOld);
        }
        let mut standing = self.store(&name).standing().unwrap();
        standing.confirms = !name.ends_with("dated");
        Ok(standing)
    }
    fn offer(
        &self,
        to: Option<&ConnectTarget>,
        offer: &CommitKeyOffer,
    ) -> Result<CommitKeyHeld, link::Error> {
        let name = Self::name(to);
        let private = offer.seed.is_some();
        self.offers.lock().unwrap().push((name.clone(), private));
        let held = self.store(&name).take(offer, u64::MAX / 2).unwrap();
        if *self.silent.lock().unwrap() {
            return Err(link::Error::TooOld);
        }
        Ok(held)
    }
    fn devices(&self) -> Vec<Device> {
        self.devices.lock().unwrap().clone()
    }
}

/// Starts sharing with every computer kept under `root`.
pub(crate) fn install(cx: &mut TestAppContext, root: &Path) -> Arc<impl Carrier + use<>> {
    sharing(cx, root)
}

/// As [`install`], with a phone called `name` that signs for this computer.
pub(crate) fn install_with_phone(
    cx: &mut TestAppContext,
    root: &Path,
    name: &str,
) -> Arc<impl Carrier + use<>> {
    let fake = sharing(cx, root);
    *fake.devices.lock().unwrap() = vec![Device {
        name: name.into(),
        public: "ecdsa-sha2-nistp256 AAAA".into(),
        fingerprint: Some("SHA256:x".into()),
    }];
    fake
}

fn sharing(cx: &mut TestAppContext, root: &Path) -> Arc<Fake> {
    started(cx, root, Arc::new(Memory::default()))
}

/// The app started over what `keeper` and `root` already keep.
fn started(
    cx: &mut TestAppContext,
    root: &Path,
    keeper: Arc<dyn Keeper + Send + Sync>,
) -> Arc<Fake> {
    let fake = Arc::new(Fake {
        root: root.to_owned(),
        keeper: keeper.clone(),
        offers: Mutex::default(),
        silent: Mutex::default(),
        down: Mutex::default(),
        devices: Mutex::default(),
    });
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_global(CommitKeys::new(
            Some(root.join("app")),
            Some(root.join(HERE)),
            keeper,
            fake.clone(),
        ));
        CommitKeys::start(cx);
    });
    cx.run_until_parked();
    fake
}

fn fleet(cx: &mut TestAppContext, names: &[&str]) {
    cx.update(|cx| CommitKeys::fleet(cx, &hosts(names)));
    cx.run_until_parked();
}

fn hosts(names: &[&str]) -> FleetHosts {
    FleetHosts::of(
        "f",
        names.iter().map(|name| {
            let target = (*name != "withheld").then(|| ConnectTarget::Ssh {
                target: format!("me@{name}"),
                session: "default".into(),
            });
            ((*name).to_owned(), target)
        }),
    )
}

/// As when the person made the key with `id` in the fleet.
fn allow(cx: &mut TestAppContext, id: &str) {
    cx.update(|cx| {
        cx.update_global::<CommitKeys, _>(|this, _| {
            let ledger = this.ledger.as_mut().unwrap();
            ledger.entry(id.to_owned()).or_default().allowed = true;
        });
    });
}

fn act(cx: &mut TestAppContext, act: impl FnOnce(&mut App)) {
    cx.update(act);
    cx.run_until_parked();
}

/// Each computer but this one, with its state and whether it is `kept`.
fn listed(cx: &mut TestAppContext) -> Vec<(String, State, bool)> {
    let all = cx.update(|cx| CommitKeys::computers(cx));
    all.into_iter()
        .filter(|computer| computer.id != HERE)
        .map(|computer| (computer.id, computer.state, computer.kept))
        .collect()
}

fn row(id: &str, state: State, kept: bool) -> (String, State, bool) {
    (id.to_owned(), state, kept)
}

fn sent(name: &str, private: bool) -> (String, bool) {
    (name.to_owned(), private)
}

#[gpui::test]
fn each_computer_that_protects_the_key_gets_it(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "old", "plain", "withheld"]);
    assert!(fake.offered().is_empty(), "nothing to offer before a key");
    assert!(listed(cx).is_empty());

    cx.update(CommitKeys::create);
    assert_eq!(cx.update(|cx| CommitKeys::busy(cx)), Some(Busy::Creating));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| CommitKeys::busy(cx)), None);
    let offered = [
        sent(HERE, true),
        sent("me@one", true),
        sent("me@plain", false),
    ];
    assert_eq!(fake.offered(), offered);
    assert!(fake.signs(HERE) && fake.signs("me@one") && !fake.signs("me@plain"));
    assert_eq!(
        listed(cx),
        [
            row("old", State::Old, false),
            row("one", State::Holds, true),
            row("plain", State::Unprotected, false),
            row("withheld", State::Unreachable, false),
        ]
    );

    // One that joins is told which key, and waits for the person: any
    // member of the fleet may have added it. The rest are left alone.
    fleet(cx, &["one", "plain", "new"]);
    assert_eq!(fake.offered(), [sent("me@new", false)]);
    assert!(!fake.signs("me@new"));
    assert_eq!(listed(cx)[0], row("new", State::New, false));
    act(cx, CommitKeys::check);
    assert!(fake.offered().is_empty());
    act(cx, |cx| CommitKeys::copy_to(cx, "new"));
    assert_eq!(fake.offered(), [sent("me@new", true)]);
    assert!(fake.signs("me@new"));
    assert_eq!(listed(cx)[0], row("new", State::Holds, true));

    act(cx, CommitKeys::remove);
    assert!(!fake.signs(HERE) && !fake.signs("me@one") && !fake.signs("me@new"));
    assert!(listed(cx).is_empty());
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), None);
}

#[gpui::test]
fn one_computer_loses_the_key_until_the_person_copies_it_back(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "two"]);
    act(cx, CommitKeys::create);
    act(cx, |cx| CommitKeys::remove_from(cx, "one"));
    assert!(!fake.signs("me@one") && fake.signs("me@two"));
    let gone = [
        row("one", State::Removed, false),
        row("two", State::Holds, true),
    ];
    assert_eq!(listed(cx), gone);
    // Nor does a new key go there.
    act(cx, CommitKeys::create);
    assert_eq!(listed(cx), gone);
    act(cx, |cx| CommitKeys::copy_to(cx, "one"));
    assert!(fake.signs("me@one"));
}

/// Neither silence, nor distance, nor leaving the fleet hides a copy, and
/// the next start of the app still knows of it.
#[gpui::test]
fn a_computer_that_may_have_the_key_stays_listed(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "two"]);
    *fake.silent.lock().unwrap() = true;
    act(cx, CommitKeys::create);
    assert!(listed(cx).iter().all(|(_, _, kept)| *kept));
    *fake.silent.lock().unwrap() = false;

    *fake.down.lock().unwrap() = true;
    act(cx, CommitKeys::remove);
    assert_eq!(listed(cx).len(), 2, "not removed there yet");
    fleet(cx, &["one"]);
    assert_eq!(listed(cx)[1], row("two", State::Left, true));

    let fake = started(cx, root.path(), fake.keeper.clone());
    // Before the fleet answers, which it may never do.
    let waiting = ["one", "two"].map(|id| row(id, State::Waiting, true));
    assert_eq!(listed(cx), waiting);
    fleet(cx, &["one"]);
    assert_eq!(listed(cx), [row("two", State::Left, true)]);
    assert!(!fake.signs("me@one"));
    act(cx, |cx| CommitKeys::forget(cx, "two"));
    assert!(listed(cx).is_empty());
}

#[gpui::test]
fn a_later_key_from_another_computer_stays_until_told(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    let later = crate::chat::now_ms() + 60_000;
    fake.store("me@one").create("other", later).unwrap();
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    assert_eq!(listed(cx), [row("one", State::Other, false)]);
    act(cx, |cx| CommitKeys::copy_to(cx, "one"));
    assert_eq!(listed(cx), [row("one", State::Holds, true)]);
    // Its clock being ahead does not make the next key another's.
    act(cx, CommitKeys::create);
    assert_eq!(listed(cx), [row("one", State::Holds, true)]);

    fake.store("me@one").create("other", later * 2).unwrap();
    act(cx, |cx| CommitKeys::remove_from(cx, "one"));
    assert_eq!(listed(cx), [row("one", State::Removed, false)]);
    assert!(!fake.signs("me@one"));
}

/// Withdrawn, or moved, while it answers what it can protect.
#[gpui::test]
fn a_computer_withdrawn_while_asked_is_sent_nothing(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    act(cx, CommitKeys::create);
    fake.offered();
    allow(cx, "one");
    let target = |target: Option<&str>| {
        let ssh = |target: &str| ConnectTarget::Ssh {
            target: target.into(),
            session: "default".into(),
        };
        FleetHosts::of("f", [("one".to_owned(), target.map(ssh))])
    };
    cx.update(|cx| {
        CommitKeys::fleet(cx, &target(Some("me@one")));
        CommitKeys::fleet(cx, &target(None));
    });
    cx.run_until_parked();
    assert!(fake.offered().is_empty());
    assert_eq!(listed(cx), [row("one", State::Unreachable, false)]);

    cx.update(|cx| {
        CommitKeys::fleet(cx, &target(Some("me@one")));
        CommitKeys::fleet(cx, &target(Some("me@moved")));
    });
    cx.run_until_parked();
    assert_eq!(fake.offered(), [sent("me@moved", true)]);
}

/// Making a key takes a moment, in which a fleet member may add a host.
#[gpui::test]
fn a_computer_that_joins_while_the_key_is_made_waits(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "leaves"]);
    cx.update(|cx| {
        CommitKeys::create(cx);
        CommitKeys::fleet(cx, &hosts(&["joins", "one"]));
    });
    cx.run_until_parked();
    let offered = [
        sent(HERE, true),
        sent("me@joins", false),
        sent("me@one", true),
    ];
    assert_eq!(fake.offered(), offered);
    let rows = [
        row("joins", State::New, false),
        row("one", State::Holds, true),
    ];
    assert_eq!(listed(cx), rows);
}

/// The new key is what keeps it from a computer that left, so having had the
/// old one is no approval when any fleet member adds that computer again.
#[gpui::test]
fn a_computer_that_left_before_a_new_key_waits_when_it_returns(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "two"]);
    act(cx, CommitKeys::create);
    fleet(cx, &["one"]);
    fake.offered();
    act(cx, CommitKeys::create);
    assert_eq!(fake.offered(), [sent(HERE, true), sent("me@one", true)]);
    // Still listed: it may have the old one.
    let left = [
        row("one", State::Holds, true),
        row("two", State::Left, true),
    ];
    assert_eq!(listed(cx), left);

    fleet(cx, &["one", "two"]);
    assert_eq!(fake.offered(), [sent("me@two", false)]);
    assert!(!fake.signs("me@two"));
    assert_eq!(listed(cx)[1], row("two", State::New, false));
    act(cx, |cx| CommitKeys::copy_to(cx, "two"));
    assert!(fake.signs("me@two"));
}

/// Removed there, or replaced everywhere, once all that is left is to send it.
#[gpui::test]
fn a_change_as_the_key_is_about_to_go_stops_it(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    act(cx, CommitKeys::create);
    fake.offered();
    let about_to_send = |cx: &mut TestAppContext, name: &str| {
        allow(cx, name);
        cx.update(|cx| CommitKeys::fleet(cx, &hosts(&[name])));
        let unsure = |cx: &mut App| {
            let ledger = cx.global::<CommitKeys>().ledger.as_ref();
            ledger
                .and_then(|all| all.get(name))
                .is_some_and(|it| it.unsure)
        };
        while !cx.update(|cx| unsure(cx)) {
            assert!(cx.executor().tick(), "never about to send");
        }
        assert!(fake.offered().is_empty());
    };
    about_to_send(cx, "one");
    act(cx, |cx| CommitKeys::remove_from(cx, "one"));
    assert!(fake.offered().is_empty() && !fake.signs("me@one"));
    assert_eq!(listed(cx), [row("one", State::Removed, false)]);

    about_to_send(cx, "two");
    act(cx, CommitKeys::create);
    // The new key only, once.
    assert_eq!(fake.offered(), [sent(HERE, true), sent("me@two", true)]);
    assert_eq!(listed(cx), [row("two", State::Holds, true)]);
}

/// The note of where a copy goes is on disk first, or it does not go.
#[gpui::test]
fn a_copy_that_cannot_be_written_down_is_not_sent(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    act(cx, CommitKeys::create);
    fake.offered();
    let file = root.path().join("app").join(LEDGER);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();
    allow(cx, "one");
    fleet(cx, &["one"]);
    assert!(fake.offered().is_empty() && !fake.signs("me@one"));
    assert_eq!(listed(cx), [row("one", State::Unreachable, false)]);
    assert!(cx.update(|cx| CommitKeys::error(cx)).is_some());

    std::fs::remove_dir_all(&file).unwrap();
    act(cx, CommitKeys::check);
    assert_eq!(fake.offered(), [sent("me@one", true)]);
    assert_eq!(cx.update(|cx| CommitKeys::error(cx)), None);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("\"one\""), "{written}");
}

/// On a computer where Sheprd never kept a key, the app's folder comes first.
#[test]
fn the_original_leaves_this_computers_copy_its_private_folder() {
    let root = tempfile::tempdir().unwrap();
    let agents = root.path().join("remote").join("signing");
    let keeper = Arc::new(Memory::default());
    let original = Store::new(original_dir(&agents), keeper.clone());
    let made = original.create("a", 10).unwrap();
    let copy = Store::new(agents, keeper);
    assert_eq!(copy.standing().unwrap().held, None);
    let offer = CommitKeyOffer {
        updated_ms: made.updated_ms,
        public: made.key.public().map(str::to_owned),
        seed: original
            .seed()
            .unwrap()
            .map(|seed| seed.expose_secret().to_owned()),
        mode: None,
    };
    assert_eq!(copy.take(&offer, 20).unwrap(), made);
    assert!(copy.sign(b"x").unwrap().is_some());
}

/// What cannot be read may be a key in use, which only the person replaces.
#[gpui::test]
fn a_first_key_waits_until_the_old_record_is_read(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let keeper = Arc::new(Memory::default());
    Store::new(app.clone(), keeper.clone())
        .create("a", 10)
        .unwrap();
    std::fs::write(app.join(commit_key::RECORD), "not a record").unwrap();
    cx.update(|cx| {
        let carrier = Arc::new(Shell);
        cx.set_global(CommitKeys::new(Some(app), None, keeper, carrier));
        assert_eq!(CommitKeys::create_unless_made(cx), Err(NotFirst::Busy));
        CommitKeys::start(cx);
    });
    cx.executor().allow_parking();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(CommitKeys::create_unless_made(cx), Err(NotFirst::Unread)));
}

/// This app made none, but another computer's did and sent it here.
#[gpui::test]
async fn a_key_from_another_computer_is_not_replaced_by_a_first_one(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    let theirs = fake.store(HERE).create("other", 10).unwrap();
    let first = cx.update(CommitKeys::create_first).await;
    assert_eq!(first, Err(NotFirst::Exists));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), None);
    assert!(fake.offered().is_empty());
    assert_eq!(fake.store(HERE).held().unwrap(), Some(theirs));

    let record = root.path().join(HERE).join(commit_key::RECORD);
    std::fs::write(record, "not a record").unwrap();
    let first = cx.update(CommitKeys::create_first).await;
    assert_eq!(first, Err(NotFirst::Unread));
}

fn approval(fake: &Fake, name: &str) -> Option<Approval> {
    let held = fake.store(name).held().unwrap()?;
    Some(held.mode.approval)
}

fn chosen(cx: &mut TestAppContext) -> Approval {
    cx.update(|cx| CommitKeys::approval(cx))
}

/// The same key throughout: only the choice travels.
#[gpui::test]
fn the_choice_to_confirm_reaches_every_computer(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, |cx| CommitKeys::choose(cx, Approval::Ask));
    assert_eq!(chosen(cx), Approval::Ask, "before any key");
    act(cx, CommitKeys::create);
    let public = cx.update(|cx| CommitKeys::public(cx));
    fake.offered();
    for chosen in [Approval::AtOnce, Approval::Ask] {
        act(cx, |cx| CommitKeys::choose(cx, chosen));
        assert_eq!(fake.offered(), [sent(HERE, false), sent("me@one", false)]);
        for name in [HERE, "me@one"] {
            assert_eq!(approval(&fake, name), Some(chosen));
            assert!(fake.signs(name));
        }
    }
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), public);
    let _again = started(cx, root.path(), fake.keeper.clone());
    assert_eq!(chosen(cx), Approval::Ask, "kept on disk");
}

/// One that cannot ask would sign without the person, so it loses the key
/// until they do not mind.
#[gpui::test]
fn a_computer_too_old_to_ask_gets_no_key_to_sign_with(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["dated"]);
    act(cx, CommitKeys::create);
    assert!(fake.signs("me@dated"));
    act(cx, |cx| CommitKeys::choose(cx, Approval::Ask));
    assert!(!fake.signs("me@dated"));
    assert_eq!(listed(cx), [row("dated", State::Old, false)]);
    act(cx, |cx| CommitKeys::choose(cx, Approval::AtOnce));
    assert!(fake.signs("me@dated"));
}

/// A phone changes the copy here; the app hears of it and passes it on.
#[gpui::test]
fn what_a_phone_chose_here_goes_everywhere(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    let now = crate::chat::now_ms();
    for (wanted, at) in [(Approval::Ask, now), (Approval::AtOnce, now + 10)] {
        fake.store(HERE).choose(wanted, at).unwrap();
        act(cx, CommitKeys::follow_here);
        assert_eq!(approval(&fake, "me@one"), Some(wanted));
    }

    let key = cx.update(|cx| CommitKeys::public(cx)).unwrap();
    fake.store(HERE).remove_everywhere(&key, now).unwrap();
    act(cx, CommitKeys::follow_here);
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), None);
    assert!(!fake.signs("me@one"));

    // Done, it does not concern the next key.
    act(cx, CommitKeys::create);
    act(cx, CommitKeys::follow_here);
    assert!(fake.signs(HERE) && fake.signs("me@one"));
}

/// Whatever runs on a host can edit its record: it may have the others ask,
/// and never stop them, nor hold on to that against the person.
#[gpui::test]
fn another_computer_cannot_stop_the_rest_from_asking(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one", "two"]);
    act(cx, CommitKeys::create);
    act(cx, |cx| CommitKeys::choose(cx, Approval::Ask));
    let theirs = crate::chat::now_ms() + 60_000;
    let loose = fake
        .store("me@one")
        .choose(Approval::AtOnce, theirs)
        .unwrap();
    act(cx, CommitKeys::check);
    assert_eq!(chosen(cx), Approval::Ask);
    for name in [HERE, "me@one", "me@two"] {
        assert_eq!(approval(&fake, name), Some(Approval::Ask), "{name}");
    }
    // Dated no later than the choice it undid (`SigningChoice` on phones).
    let undone = fake.store("me@one").held().unwrap().unwrap().mode;
    assert_eq!(undone.updated_ms, loose.mode.updated_ms);

    act(cx, |cx| CommitKeys::choose(cx, Approval::AtOnce));
    assert_eq!(approval(&fake, "me@one"), Some(Approval::AtOnce));
    let later = theirs + 60_000;
    fake.store("me@one").choose(Approval::Ask, later).unwrap();
    act(cx, CommitKeys::check);
    assert_eq!(chosen(cx), Approval::Ask);
    act(cx, CommitKeys::check);
    assert_eq!(approval(&fake, "me@two"), Some(Approval::Ask));
    // Though that computer's clock is ahead of this one's.
    act(cx, |cx| CommitKeys::choose(cx, Approval::AtOnce));
    act(cx, CommitKeys::check);
    assert_eq!(chosen(cx), Approval::AtOnce);
    assert_eq!(approval(&fake, "me@one"), Some(Approval::AtOnce));
}

#[gpui::test]
fn a_computer_that_did_not_hear_the_choice_says_so(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    let unasked = |cx: &mut TestAppContext| {
        let all = cx.update(|cx| CommitKeys::computers(cx));
        all.into_iter()
            .filter(|computer| computer.unasked)
            .map(|computer| computer.id)
            .collect::<Vec<_>>()
    };
    *fake.down.lock().unwrap() = true;
    act(cx, |cx| CommitKeys::choose(cx, Approval::Ask));
    assert_eq!(unasked(cx), ["one"]);
    *fake.down.lock().unwrap() = false;
    act(cx, CommitKeys::check);
    assert!(unasked(cx).is_empty());
}

/// Taken from this computer alone in Settings, the others keep it, also
/// while it is on its way back.
#[gpui::test]
fn removing_the_key_only_here_is_not_removing_it(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let fake = sharing(cx, root.path());
    fleet(cx, &["one"]);
    act(cx, CommitKeys::create);
    let key = cx.update(|cx| CommitKeys::public(cx)).unwrap();
    act(cx, |cx| CommitKeys::remove_from(cx, HERE));
    act(cx, CommitKeys::follow_here);
    assert!(!fake.signs(HERE) && fake.signs("me@one"));
    // Copy here was pressed, and the copy has not arrived, or failed.
    cx.update(|cx| {
        cx.update_global::<CommitKeys, _>(|this, _| {
            let ledger = this.ledger.as_mut().unwrap();
            ledger.get_mut(HERE).unwrap().excluded = false;
        });
    });
    act(cx, CommitKeys::follow_here);
    assert!(fake.signs("me@one"));
    assert_eq!(cx.update(|cx| CommitKeys::public(cx)), Some(key.clone()));

    // A phone's word is heard here all the same.
    act(cx, |cx| CommitKeys::remove_from(cx, HERE));
    let now = crate::chat::now_ms();
    fake.store(HERE).remove_everywhere(&key, now).unwrap();
    act(cx, CommitKeys::follow_here);
    assert!(!fake.signs("me@one"));
}

#[test]
fn signing_probe_falls_back_only_to_the_same_tunnel_and_account() {
    let ssh = |target: &str| ConnectTarget::Ssh {
        target: target.into(),
        session: "session".into(),
    };
    let relay = ssh("me@r-0123456789abcdef.sheprd.invalid");
    assert_eq!(
        relay_fallback(&ssh("me@d-0123456789abcdef.sheprd.invalid")),
        Some(relay.clone())
    );
    assert_eq!(relay_fallback(&relay), None);
    assert_eq!(relay_fallback(&ssh("me@framework.local")), None);
    assert_eq!(relay_fallback(&ConnectTarget::Local), None);
}
