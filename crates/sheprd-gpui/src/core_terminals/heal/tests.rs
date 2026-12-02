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

/// How a stand-in core answers a start.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Starts,
    Stale,
    Lost,
}

/// A provider standing in for a core: its generation, and how it answers.
#[derive(Debug, PartialEq)]
struct Core(u32, Answer);

fn start(core: &Core) -> Result<u32, Error> {
    match core.1 {
        Answer::Starts => Ok(core.0),
        Answer::Stale => Err(stale()),
        Answer::Lost => Err(sheprd_core_client::Error::Lost.into()),
    }
}

fn no_repair(_: bool) -> Result<Core, Error> {
    panic!("repaired a core that needed none")
}

#[test]
fn a_stale_local_core_restarts_once_and_the_start_runs_on_the_new_one() {
    let mut core = Core(1, Answer::Stale);
    let (started, replaced) = retry(&mut core, true, start, |restart| {
        assert!(restart, "a stale core is restarted");
        Ok(Core(2, Answer::Starts))
    });
    assert_eq!((started.unwrap(), replaced), (2, true));
    assert_eq!(core, Core(2, Answer::Starts));
}

#[test]
fn a_core_that_starts_is_not_repaired() {
    let mut core = Core(1, Answer::Starts);
    let (started, replaced) = retry(&mut core, true, start, no_repair);
    assert_eq!((started.unwrap(), replaced), (1, false));
}

/// Another window restarted the core while this start ran: its link is
/// lost, so it joins the new core, without restarting it again, and starts
/// there.
#[test]
fn a_link_lost_to_another_restart_joins_the_new_core() {
    let mut core = Core(1, Answer::Lost);
    let (started, replaced) = retry(&mut core, true, start, |restart| {
        assert!(!restart, "a lost link only joins");
        Ok(Core(2, Answer::Starts))
    });
    assert_eq!((started.unwrap(), replaced), (2, true));
}

#[test]
fn a_lost_link_with_no_core_to_join_fails_as_it_did() {
    let mut core = Core(1, Answer::Lost);
    let (started, replaced) = retry(&mut core, true, start, |_| Err(Error::NotBundled));
    assert!(matches!(
        started,
        Err(Error::Core(sheprd_core_client::Error::Lost))
    ));
    assert!(!replaced);
}

#[test]
fn another_hosts_stale_core_says_what_to_run_instead_of_restarting() {
    let mut core = Core(1, Answer::Stale);
    let (started, replaced) = retry(&mut core, false, start, no_repair);
    let error = started.unwrap_err();
    assert!(matches!(error, Error::StaleCore(_)), "{error:?}");
    assert!(error.to_string().contains("herdr-core server restart"));
    assert!(!replaced);
}

#[test]
fn a_failed_restart_says_why_and_what_to_run() {
    let mut core = Core(1, Answer::Stale);
    let (started, replaced) = retry(&mut core, true, start, |_| Err(Error::NotBundled));
    let error = started.unwrap_err();
    assert!(matches!(error, Error::StaleCoreRestart(_)), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("herdr-core server restart"), "{message}");
    assert!(message.contains("no herdr-core beside it"), "{message}");
    assert!(!replaced);
}

#[test]
fn a_core_still_stale_after_its_restart_says_what_to_run() {
    let mut core = Core(1, Answer::Stale);
    let (started, replaced) = retry(&mut core, true, start, |_| Ok(Core(2, Answer::Stale)));
    assert!(matches!(started, Err(Error::StaleCore(_))));
    assert!(replaced);
}

#[test]
fn other_refusals_pass_through_unchanged() {
    let mut core = Core(1, Answer::Starts);
    let (started, replaced) = retry(
        &mut core,
        true,
        |_| -> Result<u32, Error> { Err(sheprd_core_client::Error::Busy.into()) },
        no_repair,
    );
    assert!(matches!(
        started,
        Err(Error::Core(sheprd_core_client::Error::Busy))
    ));
    assert!(!replaced);
}

/// Two windows refused at once restart the core once: the second, which
/// began before the first restart, finds the count moved and only joins.
#[test]
fn only_the_first_of_two_stale_starts_restarts_the_core() {
    use crate::core_terminals::hub::restarts_now;
    assert!(restarts_now(true, 4, 4));
    assert!(!restarts_now(true, 4, 5));
    assert!(!restarts_now(false, 4, 4));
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
