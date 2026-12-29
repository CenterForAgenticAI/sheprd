//! Keeping GitHub's side in step, on a thread of its own so `gh` never
//! holds up the daemon: when remote control's hooks address comes up, and
//! hourly while it stays up, each active hook with a repository webhook
//! asks GitHub to deliver again what never reached this computer in the
//! last day; hourly, a webhook someone deleted on GitHub is forgotten, so
//! nothing says it is connected; every minute, the repositories whose changes
//! reach this computer are published, so timers there slow down; and while a trigger takes only GitHub's addresses, their
//! ranges are fetched, then refreshed daily.

use super::{Registry, address, forget_deleted, ranges};
use crate::{
    github::webhooks,
    logbook::Logbook,
    paths::Paths,
    store::{
        Store,
        hooks::{DeliveryRow, KEEP_SECONDS},
    },
};
use sheprd_chat_protocol::nudge::{self, coverage};
use sheprd_core_client::agent::Until;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LOOK_EVERY: Duration = Duration::from_secs(60);
const CATCH_UP_EVERY: i64 = 3_600;
const RANGES_EVERY: i64 = 86_400;
const RANGES_RETRY: i64 = 60;
/// Pages of a hook's deliveries one catch-up reads, for a repository so busy
/// that its last day would take many more.
const MAX_PAGES: usize = 50;
const GH_TIMEOUT: Duration = Duration::from_secs(60);

/// When GitHub's addresses are fetched: daily, and after a failure again
/// in a minute, then twice as long after each more, up to an hour. Those
/// fetched last stay meanwhile.
#[derive(Default)]
struct Fetches {
    next: i64,
    wait: i64,
}

impl Fetches {
    fn due(&self, now: i64) -> bool {
        now >= self.next
    }

    fn done(&mut self, fetched: bool, now: i64) {
        self.wait = if fetched {
            0
        } else {
            (self.wait * 2).clamp(RANGES_RETRY, CATCH_UP_EVERY)
        };
        self.next = now + if fetched { RANGES_EVERY } else { self.wait };
    }
}

/// The repositories whose own webhook works: GitHub knows its present URL
/// and secret, and a signed delivery came within the days the log is kept.
/// A script's webhook does not count, as it reports only what it filters.
/// The log drops old deliveries only as new ones come, so one that stopped
/// is told by the time of its last.
fn covered(store: &Store, now: i64) -> crate::Result<Vec<String>> {
    let mut repos = Vec::new();
    for hook in store.hooks()? {
        if let Some(repo) = hook.repository()
            && hook.github.is_some()
            && !hook.github_pending
            && let Some((at, _)) = store.last_accepted(&hook.path, &hook.name)?
            && now.saturating_sub(at) <= KEEP_SECONDS
        {
            repos.push(repo.to_owned());
        }
    }
    Ok(repos)
}

/// Which hooks catch up when.
#[derive(Default)]
struct CatchUps {
    /// The hooks active and reachable at the last look.
    known: HashSet<String>,
    at: i64,
}

impl CatchUps {
    /// The hooks to catch up at `now`, of those `active`: every one hourly,
    /// and one that was not active, or not reachable, until now at once.
    fn due(&mut self, ready: bool, active: HashSet<String>, now: i64) -> HashSet<String> {
        if !ready {
            self.known.clear();
            return HashSet::new();
        }
        let due = if now.saturating_sub(self.at) >= CATCH_UP_EVERY {
            self.at = now;
            active.clone()
        } else {
            active.difference(&self.known).cloned().collect()
        };
        self.known = active;
        due
    }
}

pub struct Keeper {
    pub paths: Paths,
    pub gh: Option<PathBuf>,
    pub registry: Arc<Registry>,
    pub ranges: ranges::Shared,
    pub log: Logbook,
    pub stop: Arc<AtomicBool>,
}

pub fn spawn(keeper: Keeper) -> JoinHandle<()> {
    thread::spawn(move || keeper.run())
}

impl Keeper {
    fn run(&self) {
        let mut catch_ups = CatchUps::default();
        let mut fetches = Fetches::default();
        let mut checked = 0;
        while !self.stop.load(Ordering::Relaxed) {
            let now = crate::runner::now();
            // The daemon reads the scripts first; until then none is known.
            let Some(active) = self.registry.tokens() else {
                self.sleep(Duration::from_secs(1));
                continue;
            };
            if (self.registry.wants_github_ranges() || self.nudged_repositories())
                && fetches.due(now)
            {
                fetches.done(self.fetch_ranges(), now);
            }
            let ready = address::base().is_ok();
            self.publish_coverage(ready, now);
            let due = catch_ups.due(ready, active, now);
            if !due.is_empty() {
                self.catch_up(&due, now);
            }
            if now.saturating_sub(checked) >= CATCH_UP_EVERY {
                checked = now;
                self.forget_deleted();
            }
            self.sleep(LOOK_EVERY);
        }
    }

    /// Forgets each recorded webhook its repository no longer has. A
    /// repository that cannot be read keeps its own.
    fn forget_deleted(&self) {
        let recorded = Store::open(&self.paths.database())
            .and_then(|store| store.hooks().map(|hooks| (store, hooks)));
        let (store, hooks) = match recorded {
            Ok(recorded) => recorded,
            Err(error) => {
                self.log.warn(format!("webhooks: {error}"));
                return;
            }
        };
        let slugs = hooks
            .iter()
            .filter_map(|hook| hook.github.as_ref())
            .map(|(slug, _)| slug.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        for slug in slugs {
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            // Read again: one may have been made since the last repository.
            let forgotten = store.hooks().and_then(|recorded| {
                let listed = webhooks::list(self.gh.as_deref(), &slug, self.until())?;
                forget_deleted(&store, &slug, &recorded, &listed)
            });
            match forgotten {
                Ok(names) if names.is_empty() => {}
                Ok(names) => self.log.info(format!(
                    "webhooks: {slug} no longer has the webhook of {}",
                    names.join(", ")
                )),
                Err(error) => self.log.warn(format!("webhooks: {slug}: {error}")),
            }
        }
    }

    /// Tells the desktop app and the chats which repositories' changes reach
    /// this computer as nudges, so their timers slow down. When deliveries
    /// cannot come, the list is left to lapse.
    fn publish_coverage(&self, ready: bool, now: i64) {
        let Some(rail) = self.paths.worktree_rail.as_ref().filter(|_| ready) else {
            return;
        };
        let now_ms = u64::try_from(now).unwrap_or_default().saturating_mul(1_000);
        let published = Store::open(&self.paths.database())
            .and_then(|store| covered(&store, now))
            .and_then(|repos| {
                let dir = nudge::dir_beside(rail);
                coverage::publish(&dir, repos, now_ms).map_err(crate::Error::io(dir))
            });
        if let Err(error) = published {
            self.log
                .warn(format!("webhooks: could not say what they cover: {error}"));
        }
    }

    /// Whether a repository has its own webhook, which takes only GitHub's
    /// addresses once they are known.
    fn nudged_repositories(&self) -> bool {
        Store::open(&self.paths.database())
            .and_then(|store| store.hooks())
            .is_ok_and(|hooks| hooks.iter().any(|hook| hook.repository().is_some()))
    }

    fn sleep(&self, total: Duration) {
        let end = Instant::now() + total;
        while Instant::now() < end && !self.stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(500));
        }
    }

    fn until(&self) -> Until<'_> {
        Until {
            deadline: Instant::now() + GH_TIMEOUT,
            stop: &self.stop,
        }
    }

    /// Whether GitHub's addresses were read.
    fn fetch_ranges(&self) -> bool {
        match webhooks::hook_ranges(self.gh.as_deref(), self.until()) {
            Ok(blocks) => {
                let parsed = blocks
                    .iter()
                    .filter_map(|block| ranges::Cidr::parse(block))
                    .collect::<Vec<_>>();
                if parsed.is_empty() {
                    self.log.warn("webhooks: GitHub named no addresses");
                    return false;
                }
                self.log
                    .info(format!("webhooks: {} GitHub address blocks", parsed.len()));
                self.ranges.replace(parsed);
                true
            }
            Err(error) => {
                self.log.warn(format!(
                    "webhooks: could not read GitHub's addresses ({error}); without any, from_github triggers take nothing"
                ));
                false
            }
        }
    }

    /// The deliveries of webhook `id` on `slug` to ask for again, read page by
    /// page to a day ago, or until there are as many as one catch-up asks for.
    /// A page that fails ends the reading: an attempt that got through is
    /// newer than the one it repeats, so the pages before it are enough to
    /// judge those they list.
    fn lost(
        &self,
        name: &str,
        (slug, id): (&str, u64),
        now: i64,
        known: impl Fn(&str) -> bool,
    ) -> Vec<(u64, String)> {
        // Each page judges the ones before it again: the store is read once.
        let seen = RefCell::new(HashMap::<String, bool>::new());
        let known = |guid: &str| {
            if let Some(known) = seen.borrow().get(guid) {
                return *known;
            }
            let known = known(guid);
            seen.borrow_mut().insert(guid.to_owned(), known);
            known
        };
        let mut sent = Vec::new();
        let mut lost = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let page = webhooks::deliveries(
                self.gh.as_deref(),
                slug,
                id,
                cursor.as_deref(),
                self.until(),
            );
            let (page, next) = match page {
                Ok(page) => page,
                Err(error) => {
                    self.log.warn(format!("webhooks: {name}: {error}"));
                    return lost;
                }
            };
            let past = page
                .last()
                .is_none_or(|oldest| oldest.delivered_at < now - webhooks::CATCH_UP_SECONDS);
            sent.extend(page);
            lost = webhooks::to_redeliver(&sent, now, known);
            if past || next.is_none() || lost.len() >= webhooks::MAX_REDELIVERIES {
                return lost;
            }
            cursor = next;
        }
        self.log.warn(format!(
            "webhooks: {name}: more than {MAX_PAGES} pages of deliveries in a day; older ones are not asked for again"
        ));
        lost
    }

    fn catch_up(&self, due: &HashSet<String>, now: i64) {
        let store = match Store::open(&self.paths.database()) {
            Ok(store) => store,
            Err(error) => {
                self.log.warn(format!("webhooks: catch-up: {error}"));
                return;
            }
        };
        let Ok(hooks) = store.hooks() else {
            return;
        };
        for hook in hooks {
            let Some((slug, id)) = &hook.github else {
                continue;
            };
            // A repository's own hook is never due here: a nudge it missed
            // is of no use later, when the timers have read what it was about.
            if !due.contains(&hook.token) || self.stop.load(Ordering::Relaxed) {
                continue;
            }
            let known = |guid: &str| {
                store
                    .delivery_known(&hook.path, &hook.name, guid, now)
                    .unwrap_or(true)
            };
            let lost = self.lost(&hook.name, (slug, *id), now, known);
            for (delivery, guid) in &lost {
                let guid = guid.chars().take(64).collect::<String>();
                // Written first: GitHub may deliver before it answers, and
                // that run must know it comes late.
                let row = DeliveryRow {
                    about: Default::default(),
                    delivery: guid.clone(),
                    event: String::new(),
                    size: 0,
                    received_at: now,
                    status: 0,
                    outcome: "requested".to_owned(),
                };
                if let Err(error) = store.record_delivery(&hook.path, &hook.name, &row) {
                    self.log.warn(format!("webhooks: {}: {error}", hook.name));
                    break;
                }
                if let Err(error) =
                    webhooks::redeliver(self.gh.as_deref(), slug, *id, *delivery, self.until())
                {
                    self.log.warn(format!("webhooks: {}: {error}", hook.name));
                    let _ = store.forget_requested(&hook.path, &hook.name, &guid);
                    break;
                }
            }
            if !lost.is_empty() {
                self.log.info(format!(
                    "webhooks: {}: asked GitHub for {} missed deliveries",
                    hook.name,
                    lost.len()
                ));
            }
        }
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::hooks::Entry;
    use sheprd_automation::{Webhook, webhook::Verify};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_a_connected_repository_webhook_that_delivered_covers_its_repository() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.state).unwrap();
        let store = Store::open(&paths.database()).unwrap();
        let now = 2_000_000_000;
        let delivery = |id: &str, status| DeliveryRow {
            about: Default::default(),
            delivery: id.into(),
            event: "push".into(),
            size: 2,
            received_at: now,
            status,
            outcome: if status == 202 { "nudged" } else { "unsigned" }.into(),
        };
        let row = store.repository_hook("Org/App", now).unwrap();
        // A delivery, but GitHub was never given the webhook.
        store
            .record_delivery(&row.path, &row.name, &delivery("refused", 401))
            .unwrap();
        assert!(covered(&store, now).unwrap().is_empty());
        store
            .set_hook_github(&row.path, &row.name, Some(("Org/App", 9)))
            .unwrap();
        // Registered, but nothing signed ever arrived.
        assert!(covered(&store, now).unwrap().is_empty());
        store
            .record_delivery(&row.path, &row.name, &delivery("signed", 202))
            .unwrap();
        assert_eq!(covered(&store, now).unwrap(), ["org/app"]);
        // It stopped: its last delivery stays in the log, as none follows.
        assert_eq!(covered(&store, now + KEEP_SECONDS).unwrap(), ["org/app"]);
        assert!(covered(&store, now + KEEP_SECONDS + 1).unwrap().is_empty());
        // A script's webhook reports only what its script filters for.
        store.hook("/s/ci.luau", "main-ci", now).unwrap();
        store
            .set_hook_github("/s/ci.luau", "main-ci", Some(("o/r", 10)))
            .unwrap();
        store
            .record_delivery("/s/ci.luau", "main-ci", &delivery("script", 202))
            .unwrap();
        assert_eq!(covered(&store, now).unwrap(), ["org/app"]);
    }

    #[test]
    fn catching_up_asks_once_for_what_never_arrived() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.state).unwrap();
        let log = dir.path().join("gh.log");
        let now = 2_000_000_000;
        let at = |seconds: i64| jiff::Timestamp::from_second(seconds).unwrap().to_string();
        let deliveries = format!(
            "HTTP/2.0 200 OK\r\nLink: <https://api.github.com/x?cursor=v1_2>; rel=\"next\"\r\n\r\n{}",
            format_args!(
                r#"[{{"id": 12, "guid": "fine", "delivered_at": "{}", "status_code": 202}}]"#,
                at(now - 300)
            )
        );
        // Newer deliveries pushed the lost one off the first page.
        let older = format!(
            r#"[{{"id": 11, "guid": "lost", "delivered_at": "{}", "status_code": 0}}]"#,
            at(now - 600),
        );
        std::fs::write(dir.path().join("older.json"), older).unwrap();
        std::fs::write(dir.path().join("deliveries.json"), deliveries).unwrap();
        let gh = dir.path().join("gh");
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  *cursor=v1_2*) cat '{}' ;;\n  *'GET repos/o/r/hooks/9/deliveries'*) cat '{}' ;;\n  *attempts*) grep -qs requested '{}'* && touch '{}'; test ! -e '{}' ;;\nesac\n",
                log.display(),
                dir.path().join("older.json").display(),
                dir.path().join("deliveries.json").display(),
                paths.database().display(),
                dir.path().join("marked").display(),
                dir.path().join("refuse").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();

        let store = Store::open(&paths.database()).unwrap();
        let row = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
        store
            .set_hook_github("/s/ci.luau", "main-ci", Some(("o/r", 9)))
            .unwrap();
        let registry = Arc::new(Registry::default());
        registry.replace(HashMap::from([(
            row.token.clone(),
            Arc::new(Entry {
                path: "/s/ci.luau".into(),
                approved: "hash".into(),
                trigger: 0,
                name: "main-ci".into(),
                secret: row.secret.clone(),
                webhook: Webhook {
                    verify: Verify::Github,
                    repo: None,
                    events: Vec::new(),
                    from_github: false,
                    filters: Vec::new(),
                    max_age: None,
                    coalesce: None,
                },
            }),
        )]));
        let keeper = Keeper {
            paths: paths.clone(),
            gh: Some(gh),
            registry,
            ranges: ranges::Shared::default(),
            log: Logbook::new(paths.log()),
            stop: Arc::default(),
        };
        let due = keeper.registry.tokens().unwrap();
        // GitHub cannot be asked: nothing is marked as asked for.
        std::fs::write(dir.path().join("refuse"), "").unwrap();
        keeper.catch_up(&due, now);
        assert!(
            dir.path().join("marked").exists(),
            "the store says so before GitHub is asked"
        );
        assert!(
            !store
                .delivery_known("/s/ci.luau", "main-ci", "lost", now)
                .unwrap()
        );
        std::fs::remove_file(dir.path().join("refuse")).unwrap();
        std::fs::remove_file(&log).unwrap();
        keeper.catch_up(&due, now);
        keeper.catch_up(&due, now + 60);
        let calls = std::fs::read_to_string(&log).unwrap();
        let asked = calls
            .lines()
            .filter(|line| line.contains("attempts"))
            .collect::<Vec<_>>();
        assert_eq!(
            asked,
            ["api --method POST repos/o/r/hooks/9/deliveries/11/attempts"]
        );
        assert!(
            store
                .delivery_requested("/s/ci.luau", "main-ci", "lost")
                .unwrap()
        );

        // It came and was refused as too many: the next hour asks again.
        let refused = DeliveryRow {
            about: Default::default(),
            delivery: "lost".into(),
            event: "push".into(),
            size: 2,
            received_at: now + 1,
            status: 429,
            outcome: "queue_full".into(),
        };
        store
            .record_delivery("/s/ci.luau", "main-ci", &refused)
            .unwrap();
        let asked = || {
            let calls = std::fs::read_to_string(&log).unwrap();
            calls.lines().filter(|l| l.contains("attempts")).count()
        };
        keeper.catch_up(&due, now + CATCH_UP_EVERY);
        assert_eq!(asked(), 2);
        // It ran: never again.
        let fired = DeliveryRow {
            about: Default::default(),
            status: 202,
            outcome: "fired".into(),
            ..refused
        };
        store
            .record_delivery("/s/ci.luau", "main-ci", &fired)
            .unwrap();
        keeper.catch_up(&due, now + 2 * CATCH_UP_EVERY);
        assert_eq!(asked(), 2);
    }

    #[test]
    fn hooks_catch_up_when_they_become_active_or_reachable_and_hourly() {
        let set = |tokens: &[&str]| {
            tokens
                .iter()
                .map(|t| (*t).to_owned())
                .collect::<HashSet<_>>()
        };
        let mut catch_ups = CatchUps::default();
        let now = 1_000_000;
        // Nothing active yet: that look uses up no hour.
        assert!(catch_ups.due(true, set(&[]), now).is_empty());
        assert_eq!(catch_ups.due(true, set(&["a"]), now + 60), set(&["a"]));
        assert!(catch_ups.due(true, set(&["a"]), now + 120).is_empty());
        assert_eq!(
            catch_ups.due(true, set(&["a", "b"]), now + 180),
            set(&["b"])
        );
        assert!(catch_ups.due(false, set(&["a", "b"]), now + 240).is_empty());
        assert_eq!(
            catch_ups.due(true, set(&["a", "b"]), now + 300),
            set(&["a", "b"])
        );
        assert_eq!(
            catch_ups.due(true, set(&["a", "b"]), now + 3_600),
            set(&["a", "b"])
        );
    }

    #[test]
    fn a_failed_fetch_of_githubs_addresses_is_tried_again_soon() {
        let mut fetches = Fetches::default();
        assert!(fetches.due(1_000));
        fetches.done(false, 1_000);
        assert!(!fetches.due(1_059));
        assert!(fetches.due(1_060));
        fetches.done(false, 1_060);
        assert!(!fetches.due(1_179));
        for _ in 0..10 {
            fetches.done(false, 2_000);
        }
        assert!(fetches.due(2_000 + CATCH_UP_EVERY));
        fetches.done(true, 9_000);
        assert!(!fetches.due(9_000 + RANGES_EVERY - 1));
        fetches.done(false, 100_000);
        assert!(fetches.due(100_060));
    }
}
