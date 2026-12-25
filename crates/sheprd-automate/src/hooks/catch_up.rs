//! Keeping GitHub's side in step, on a thread of its own so `gh` never
//! holds up the daemon: when remote control's hooks address comes up, and
//! hourly while it stays up, each active hook with a repository webhook
//! asks GitHub to deliver again what never reached this computer in the
//! last day; and while a trigger takes only GitHub's addresses, their
//! ranges are fetched, then refreshed daily.

use super::{Registry, address, ranges};
use crate::{
    github::webhooks,
    logbook::Logbook,
    paths::Paths,
    store::{Store, hooks::DeliveryRow},
};
use sheprd_core_client::agent::Until;
use std::{
    collections::HashSet,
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
            let due = catch_ups.due(address::base().is_ok(), active, now);
            if !due.is_empty() {
                self.catch_up(&due, now);
            }
            self.sleep(LOOK_EVERY);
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
            let sent = match webhooks::deliveries(self.gh.as_deref(), slug, *id, self.until()) {
                Ok(sent) => sent,
                Err(error) => {
                    self.log.warn(format!("webhooks: {}: {error}", hook.name));
                    continue;
                }
            };
            let known = |guid: &str| {
                store
                    .delivery_known(&hook.path, &hook.name, guid)
                    .unwrap_or(true)
            };
            let lost = webhooks::to_redeliver(&sent, now, known);
            for (delivery, guid) in &lost {
                let guid = guid.chars().take(64).collect::<String>();
                // Written first: GitHub may deliver before it answers, and
                // that run must know it comes late.
                let row = DeliveryRow {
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
    use std::{collections::HashMap, os::unix::fs::PermissionsExt};

    #[test]
    fn catching_up_asks_once_for_what_never_arrived() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.state).unwrap();
        let log = dir.path().join("gh.log");
        let now = 2_000_000_000;
        let at = |seconds: i64| jiff::Timestamp::from_second(seconds).unwrap().to_string();
        let deliveries = format!(
            r#"[{{"id": 11, "guid": "lost", "delivered_at": "{}", "status_code": 0}},
               {{"id": 12, "guid": "fine", "delivered_at": "{}", "status_code": 202}}]"#,
            at(now - 600),
            at(now - 300)
        );
        std::fs::write(dir.path().join("deliveries.json"), deliveries).unwrap();
        let gh = dir.path().join("gh");
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  *'GET repos/o/r/hooks/9/deliveries'*) cat '{}' ;;\n  *attempts*) grep -qs requested '{}'* && touch '{}'; test ! -e '{}' ;;\nesac\n",
                log.display(),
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
                .delivery_known("/s/ci.luau", "main-ci", "lost")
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
