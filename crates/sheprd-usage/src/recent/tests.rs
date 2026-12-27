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
    read_in(dir, "claude-test", claude(), || at(now), answer)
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
    let kept = Saved::load(&dir.path().join("claude-test.json"));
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
    let path = dir.path().join("claude-test.json");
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
