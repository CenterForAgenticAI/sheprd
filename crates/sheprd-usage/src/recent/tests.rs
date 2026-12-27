use super::*;
use crate::{
    model::{Account, SESSION, WEEK},
    registry,
};
use std::cell::Cell;

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn claude() -> Provider {
    registry::find("claude").unwrap()
}

fn report(used: f64, resets: u64) -> Report {
    let window = |kind, length| Window::new(kind, used, Some(at(resets)), Some(length));
    Report::new(
        claude(),
        Account {
            email: Some(Text::service("someone@example.com")),
            plan: None,
        },
        vec![
            window(Kind::Session, SESSION),
            window(Kind::Named(Text::service("Opus")), WEEK),
        ],
    )
    .with_sections([Section::Limit(window(Kind::Weekly, WEEK))])
}

fn read_at(
    dir: &Path,
    now: u64,
    answer: impl FnOnce() -> Option<crate::Result<Report>>,
) -> Result<Reading, Error> {
    read_as(dir, now, &[], Consulted::default(), answer)
}

fn environment(variables: &[(&str, &str)]) -> Environment {
    Environment::of(
        [("HOME", "/home/someone")]
            .iter()
            .chain(variables)
            .map(|(name, value)| (name.into(), value.into())),
    )
}

/// Reads with `variables` set, an answer found by consulting `consulted`.
fn read_as(
    dir: &Path,
    now: u64,
    variables: &[(&str, &str)],
    consulted: Consulted,
    answer: impl FnOnce() -> Option<crate::Result<Report>>,
) -> Result<Reading, Error> {
    let environment = environment(variables);
    read_in(
        dir,
        claude(),
        &environment,
        || at(now),
        || (answer(), consulted),
    )
}

#[test]
fn processes_share_one_answer_until_it_is_old() {
    let dir = tempfile::tempdir().unwrap();
    let asked = Cell::new(0);
    let ask = |used| {
        asked.set(asked.get() + 1);
        Some(Ok(report(used, 90_000)))
    };
    let first = read_at(dir.path(), 1_000, || ask(40.)).unwrap();
    assert_eq!(first.windows.len(), 3);
    // The file gives back everything read, the further limits too.
    assert_eq!(read_at(dir.path(), 1_299, || ask(50.)).unwrap(), first);
    assert_eq!(asked.get(), 1);
    let second = read_at(dir.path(), 1_300, || ask(50.)).unwrap();
    assert_eq!(second.windows[0].percent(), 50);
    assert_eq!(asked.get(), 2);
}

#[test]
fn a_reset_ends_an_answer_early() {
    let dir = tempfile::tempdir().unwrap();
    read_at(dir.path(), 1_000, || Some(Ok(report(95., 1_060)))).unwrap();
    let after = read_at(dir.path(), 1_060, || Some(Ok(report(0., 20_000)))).unwrap();
    assert_eq!(after.windows[0].percent(), 0);
}

#[test]
fn a_clock_set_back_does_not_keep_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    read_at(dir.path(), 9_000, || Some(Ok(report(95., 90_000)))).unwrap();
    let now = read_at(dir.path(), 1_000, || Some(Ok(report(5., 90_000)))).unwrap();
    assert_eq!(now.windows[0].percent(), 5);
}

#[test]
fn a_failed_read_is_not_repeated_at_once_and_keeps_the_last_answer() {
    let dir = tempfile::tempdir().unwrap();
    read_at(dir.path(), 1_000, || Some(Ok(report(40., 90_000)))).unwrap();
    let failed = read_at(dir.path(), 2_000, || Some(Err(crate::Error::RateLimited)));
    assert!(matches!(failed, Err(Error::Usage(_))));
    let again = read_at(dir.path(), 2_059, || panic!("asked again"));
    assert!(matches!(again, Err(Error::RecentlyFailed)));
    let mut kept = Accounts::load(&dir.path().join("claude.json"));
    assert_eq!(kept.accounts.len(), 1);
    let kept = kept.take(&environment(&[])).unwrap();
    assert_eq!(kept.reading(claude()).unwrap().read_at, at(1_000));
    assert!(read_at(dir.path(), 2_060, || Some(Ok(report(41., 90_000)))).is_ok());
}

#[test]
fn a_missing_sign_in_is_looked_for_every_time() {
    let dir = tempfile::tempdir().unwrap();
    let none = read_at(dir.path(), 1_000, || None);
    assert!(matches!(none, Err(Error::NotSignedIn)));
    assert!(read_at(dir.path(), 1_001, || Some(Ok(report(1., 90_000)))).is_ok());
}

#[test]
fn the_file_names_no_account_and_a_broken_one_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claude.json");
    std::fs::write(&path, b"{").unwrap();
    read_at(dir.path(), 1_000, || Some(Ok(report(40., 90_000)))).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("example.com"), "{text}");
}

#[test]
fn waiting_processes_take_the_answer_of_the_one_asking() {
    let dir = tempfile::tempdir().unwrap();
    let asked = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let reading = read_at(dir.path(), 1_000, || {
                    asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    Some(Ok(report(40., 90_000)))
                });
                assert_eq!(reading.unwrap().windows[0].percent(), 40);
            });
        }
    });
    assert_eq!(asked.into_inner(), 1);
}

fn consulting(variable: &'static str) -> Consulted {
    Consulted {
        variables: [variable].into(),
        commands: false,
    }
}

#[test]
fn accounts_chosen_by_the_environment_never_share_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let read = |now, value: &str, used| {
        read_as(
            dir.path(),
            now,
            &[("MUSE_AUTH_PATH", value)],
            consulting("MUSE_AUTH_PATH"),
            || Some(Ok(report(used, 90_000))),
        )
        .unwrap()
        .windows[0]
            .percent()
    };
    assert_eq!(read(1_000, "/personal", 90.), 90);
    assert_eq!(read(1_001, "/work", 10.), 10);
    // Each still has its own, which the other's read did not replace.
    assert_eq!(read(1_002, "/personal", 1.), 90);
    assert_eq!(read(1_002, "/work", 1.), 10);
    // Unset is not the same as either.
    let unset = read_at(dir.path(), 1_003, || Some(Ok(report(55., 90_000)))).unwrap();
    assert_eq!(unset.windows[0].percent(), 55);
}

#[test]
fn one_accounts_failure_does_not_hold_back_another() {
    let dir = tempfile::tempdir().unwrap();
    let read = |value: &str, answer| {
        read_as(
            dir.path(),
            1_000,
            &[("KIMI_CODE_HOME", value)],
            consulting("KIMI_CODE_HOME"),
            || Some(answer),
        )
    };
    assert!(read("/a", Err(crate::Error::RateLimited)).is_err());
    assert!(read("/b", Ok(report(5., 90_000))).is_ok());
    assert!(matches!(
        read("/a", Ok(report(5., 90_000))),
        Err(Error::RecentlyFailed)
    ));
}

#[test]
fn variables_no_read_consulted_do_not_split_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let read = |other: &str, used| {
        read_as(
            dir.path(),
            1_000,
            &[("EDITOR_TOKEN", other)],
            Consulted::default(),
            || Some(Ok(report(used, 90_000))),
        )
        .unwrap()
        .windows[0]
            .percent()
    };
    assert_eq!(read("a", 10.), 10);
    assert_eq!(read("b", 20.), 10);
}

#[test]
fn an_answer_a_command_gave_depends_on_what_it_could_choose_an_account_by() {
    let dir = tempfile::tempdir().unwrap();
    let read = |variables: &[(&str, &str)], used| {
        let consulted = Consulted {
            commands: true,
            ..Consulted::default()
        };
        read_as(dir.path(), 1_000, variables, consulted, || {
            Some(Ok(report(used, 90_000)))
        })
        .unwrap()
        .windows[0]
            .percent()
    };
    assert_eq!(read(&[("HERDR_PANE_KEY", "1"), ("LINES", "40")], 10.), 10);
    // A terminal's own variables say nothing of the account.
    assert_eq!(read(&[("HERDR_PANE_KEY", "2"), ("LINES", "50")], 20.), 10);
    assert_eq!(read(&[("AWS_PROFILE", "work")], 30.), 30);
}

#[test]
fn the_file_never_holds_a_variables_value_and_stays_small() {
    let dir = tempfile::tempdir().unwrap();
    for number in 0..20 {
        let value = format!("secret-value-{number}");
        read_as(
            dir.path(),
            1_000,
            &[("COPILOT_API_TOKEN", &value)],
            consulting("COPILOT_API_TOKEN"),
            || Some(Ok(report(5., 90_000))),
        )
        .unwrap();
    }
    let path = dir.path().join("claude.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("secret-value"), "{text}");
    assert_eq!(Accounts::load(&path).accounts.len(), ACCOUNTS);
}

#[test]
fn a_probe_tells_every_variable_it_looked_at() {
    use crate::probe::{Consent, Exec, HostPath, Probe};
    let mut exec = Exec::Local;
    let mut cookies = crate::CookieJar::default();
    let mut probe = Probe::new(&mut exec, claude(), None, &mut cookies, Consent::Quiet);
    probe.env("SHEPRD_TEST_UNSET_A");
    probe.exists(&HostPath::env_or("SHEPRD_TEST_UNSET_B", ".none", "none"));
    probe.file(&HostPath::env_or("SHEPRD_TEST_UNSET_C", ".none", "none"));
    let consulted = probe.consulted();
    assert_eq!(
        consulted.variables.into_iter().collect::<Vec<_>>(),
        [
            "SHEPRD_TEST_UNSET_A",
            "SHEPRD_TEST_UNSET_B",
            "SHEPRD_TEST_UNSET_C"
        ]
    );
    assert!(!consulted.commands);
}
