mod cleared;

use super::{Heard, News, in_front};
use gpui::WindowId;
use sheprd_backend::{AgentStatus, TerminalId};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const DELAY: Duration = Duration::from_secs(1);

fn id(name: &str) -> TerminalId {
    TerminalId::new(name).unwrap()
}

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

fn names<T>(news: &[(TerminalId, News, T)]) -> Vec<(&str, News)> {
    news.iter().map(|(t, n, _)| (t.as_str(), *n)).collect()
}

/// `heard` with `t1` known as `before`, then as `now`, the news queued at
/// `start`.
fn heard_change(start: Instant, before: AgentStatus, now: AgentStatus) -> Heard {
    let mut heard = Heard::default();
    let t1 = id("t1");
    heard.hear(start, [(&t1, before, None)], |_| true);
    for (terminal, news) in heard.hear(after(start, 10), [(&t1, now, None)], |_| true) {
        heard.push(start, terminal, news);
    }
    heard
}

#[test]
fn the_stand_in_shell_is_in_front_only_while_its_terminal_is_shown() {
    let shell = id("t1");
    let tab = HashSet::from([id("t2"), id("t3")]);
    // The terminal is shown: its shell is in front.
    assert_eq!(
        in_front(true, None, Some(shell.clone())),
        HashSet::from([shell.clone()])
    );
    // A herdr-core tab is shown: its panes are.
    assert_eq!(in_front(true, Some(tab.clone()), None), tab);
    // A browser or code page is shown: nothing is, the shell included.
    assert!(in_front(true, None, None).is_empty());
    // An inactive window shows the user nothing.
    assert!(in_front(false, Some(tab), Some(shell)).is_empty());
}

#[test]
fn a_shell_hidden_behind_a_page_still_sounds_when_it_finishes() {
    let start = Instant::now();
    let mut heard = heard_change(start, AgentStatus::Working, AgentStatus::Done);
    // With Herdr 1 missing, a browser tab covers the stand-in shell `t1`:
    // the active group shows the page, so the shell is not passed in front.
    heard.show(WindowId::from(1), in_front(true, None, None), |_| true);
    assert_eq!(
        names(&heard.take_due(after(start, 1_000), DELAY)),
        [("t1", News::Finished)]
    );
    // Shown, it stays quiet.
    let mut heard = heard_change(start, AgentStatus::Working, AgentStatus::Done);
    heard.show(
        WindowId::from(1),
        in_front(true, None, Some(id("t1"))),
        |_| true,
    );
    assert!(heard.take_due(after(start, 1_000), DELAY).is_empty());
}
