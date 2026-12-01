use super::retry;
use crate::core_terminals::Error;
use sheprd_core_client::Method;

fn stale() -> Error {
    sheprd_core_client::Error::Refused {
        method: Method::TerminalRun,
        kind: Some("unavailable".into()),
        message: "no holder: holder build 1:2:3:4 / login None is not current for core build \
            1:2:5:6 / login None (draining=false)"
            .into(),
    }
    .into()
}

/// A provider standing in for a core: its generation, and whether it is
/// stale.
#[derive(Debug, PartialEq)]
struct Core(u32, bool);

fn start(core: &Core) -> Result<u32, Error> {
    if core.1 { Err(stale()) } else { Ok(core.0) }
}

#[test]
fn a_stale_local_core_restarts_once_and_the_start_runs_on_the_new_one() {
    let mut core = Core(1, true);
    let (started, restarted) = retry(&mut core, true, start, || Ok(Core(2, false)));
    assert_eq!((started.unwrap(), restarted), (2, true));
    assert_eq!(core, Core(2, false));
}

#[test]
fn a_core_that_starts_is_not_restarted() {
    let mut core = Core(1, false);
    let (started, restarted) = retry(&mut core, true, start, || -> Result<Core, Error> {
        panic!("restarted a core that started the terminal")
    });
    assert_eq!((started.unwrap(), restarted), (1, false));
}

#[test]
fn another_hosts_stale_core_says_what_to_run_instead_of_restarting() {
    let mut core = Core(1, true);
    let (started, restarted) = retry(&mut core, false, start, || -> Result<Core, Error> {
        panic!("restarted another host's core")
    });
    let error = started.unwrap_err();
    assert!(matches!(error, Error::StaleCore(_)), "{error:?}");
    assert!(error.to_string().contains("herdr-core server restart"));
    assert!(!restarted);
}

#[test]
fn a_failed_restart_says_why_and_what_to_run() {
    let mut core = Core(1, true);
    let (started, restarted) = retry(&mut core, true, start, || Err(Error::NotBundled));
    let error = started.unwrap_err();
    assert!(matches!(error, Error::StaleCoreRestart(_)), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("herdr-core server restart"), "{message}");
    assert!(message.contains("no herdr-core beside it"), "{message}");
    assert!(!restarted);
}

#[test]
fn a_core_still_stale_after_its_restart_says_what_to_run() {
    let mut core = Core(1, true);
    let (started, restarted) = retry(&mut core, true, start, || Ok(Core(2, true)));
    assert!(matches!(started, Err(Error::StaleCore(_))));
    assert!(restarted);
}

#[test]
fn other_refusals_pass_through_unchanged() {
    let mut core = Core(1, false);
    let (started, restarted) = retry(
        &mut core,
        true,
        |_| -> Result<u32, Error> { Err(sheprd_core_client::Error::Busy.into()) },
        || -> Result<Core, Error> { panic!("restarted for another refusal") },
    );
    assert!(matches!(
        started,
        Err(Error::Core(sheprd_core_client::Error::Busy))
    ));
    assert!(!restarted);
}

#[test]
fn a_stale_core_tells_the_user_what_to_run_on_its_own_line() {
    let error = Error::StaleCore(Box::new(stale()));
    let notice = super::stale_notice(super::advice(&error).unwrap(), std::time::Instant::now());
    assert_eq!(notice.title, "Herdr 2 needs a restart");
    assert_eq!(
        notice.kind,
        sheprd_client::protocol::SemanticNotificationKind::NeedsAttention
    );
    let body = notice.body.unwrap();
    assert!(body.contains("running programs keep running"), "{body}");
    assert!(
        body.lines().any(|line| line == "herdr-core server restart"),
        "{body}"
    );
}

#[test]
fn a_failed_restart_names_its_reason_in_the_toast() {
    let error = Error::StaleCoreRestart(Box::new(Error::NotBundled));
    let advice = super::advice(&error).unwrap();
    assert!(advice.contains("no herdr-core beside it"), "{advice}");
}

#[test]
fn other_start_failures_keep_the_flash() {
    assert!(super::advice(&Error::NotBundled).is_none());
    assert!(super::advice(&stale()).is_none());
}
