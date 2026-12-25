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
const GH_TIMEOUT: Duration = Duration::from_secs(60);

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
        let mut was_ready = false;
        let mut caught_up_at = i64::MIN;
        let mut ranges_at = i64::MIN;
        while !self.stop.load(Ordering::Relaxed) {
            let now = crate::runner::now();
            if self.registry.wants_github_ranges() && now.saturating_sub(ranges_at) >= RANGES_EVERY
            {
                ranges_at = now;
                self.fetch_ranges();
            }
            let ready = address::base().is_ok();
            if ready && (!was_ready || now.saturating_sub(caught_up_at) >= CATCH_UP_EVERY) {
                caught_up_at = now;
                self.catch_up(now);
            }
            was_ready = ready;
            self.sleep(LOOK_EVERY);
        }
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

    fn fetch_ranges(&self) {
        match webhooks::hook_ranges(self.gh.as_deref(), self.until()) {
            Ok(blocks) => {
                let parsed = blocks
                    .iter()
                    .filter_map(|block| ranges::Cidr::parse(block))
                    .collect::<Vec<_>>();
                self.log
                    .info(format!("webhooks: {} GitHub address blocks", parsed.len()));
                self.ranges.replace(parsed);
            }
            Err(error) => self.log.warn(format!(
                "webhooks: could not read GitHub's addresses ({error}); from_github triggers take nothing until then"
            )),
        }
    }

    fn catch_up(&self, now: i64) {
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
            if !self.registry.active(&hook.token) || self.stop.load(Ordering::Relaxed) {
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
                if let Err(error) =
                    webhooks::redeliver(self.gh.as_deref(), slug, *id, *delivery, self.until())
                {
                    self.log.warn(format!("webhooks: {}: {error}", hook.name));
                    break;
                }
                let row = DeliveryRow {
                    delivery: guid.chars().take(64).collect(),
                    event: String::new(),
                    size: 0,
                    received_at: now,
                    status: 0,
                    outcome: "requested".to_owned(),
                };
                let _ = store.record_delivery(&hook.path, &hook.name, &row);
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
                "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  *'GET repos/o/r/hooks/9/deliveries'*) cat '{}' ;;\nesac\n",
                log.display(),
                dir.path().join("deliveries.json").display()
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
        keeper.catch_up(now);
        keeper.catch_up(now + 60);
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
}
