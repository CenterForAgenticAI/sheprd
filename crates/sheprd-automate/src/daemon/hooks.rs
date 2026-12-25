//! `on_webhook`: the daemon keeps the hooks thread's registry to the
//! approved, active scripts, and starts a run for each delivery it hands
//! over. A delivery for a script that is still running waits for that run;
//! one whose trigger coalesces waits out its window first, and a newer one
//! with the same key takes its place.

use super::Daemon;
use crate::hooks::{Entry, Fired, QUEUE, Registry};
use sheprd_automation::{
    Schedule,
    report::Reason,
    webhook::{as_text, lookup},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, mpsc::Receiver},
};

/// What the daemon holds for webhooks between ticks.
pub(super) struct Hooks {
    pub(super) registry: Arc<Registry>,
    pub(super) fired: Receiver<Fired>,
    /// Taken deliveries whose script was still running.
    pub(super) waiting: VecDeque<Fired>,
    /// Deliveries in a coalescing window, by script, trigger and key: when
    /// the window ends, and the newest delivery.
    pub(super) coalescing: HashMap<(String, usize, String), (i64, Fired)>,
}

impl Daemon<'_> {
    /// Points every active `on_webhook` trigger's token at it; the others'
    /// tokens are answered 404 until their script is approved and on again.
    pub(super) fn sync_hooks(&mut self, paused_all: bool, now: i64) {
        let mut entries = HashMap::new();
        for (path, script) in &self.loaded {
            let hooks = script
                .plan
                .triggers
                .iter()
                .enumerate()
                .filter_map(|(index, trigger)| match &trigger.schedule {
                    Schedule::Webhook(webhook) => Some((index, trigger.name.as_deref()?, webhook)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if hooks.is_empty() || paused_all {
                continue;
            }
            let approved = self.store.approved_hash(path).ok().flatten().as_deref()
                == Some(script.fingerprint.hash.as_str());
            let on = self
                .store
                .switch(path)
                .is_ok_and(|switch| !switch.paused && !switch.disabled);
            if !(approved && on) {
                continue;
            }
            for (index, name, webhook) in hooks {
                match self.store.hook(path, name, now) {
                    Ok(row) => {
                        entries.insert(
                            row.token,
                            Arc::new(Entry {
                                path: path.clone(),
                                trigger: index,
                                name: name.to_owned(),
                                secret: row.secret,
                                webhook: (**webhook).clone(),
                            }),
                        );
                    }
                    Err(error) => self.log.warn(format!("on_webhook: {path}: {error}")),
                }
            }
        }
        self.hooks.registry.replace(entries);
    }

    /// Starts a run for each delivery handed over whose script is free.
    pub(super) fn take_hooks(&mut self, now: i64) {
        while let Ok(fired) = self.hooks.fired.try_recv() {
            if let Some((key, window)) = self.coalesce_key(&fired) {
                let slot = (fired.path.clone(), fired.trigger, key);
                if let Some((_, newest)) = self.hooks.coalescing.get_mut(&slot) {
                    *newest = fired;
                } else if self.hooks.coalescing.len() < QUEUE {
                    let ends = now.saturating_add(i64::try_from(window).unwrap_or(i64::MAX));
                    self.hooks.coalescing.insert(slot, (ends, fired));
                } else {
                    self.log.warn(format!(
                        "on_webhook: {}: dropped a delivery; {QUEUE} windows already open",
                        fired.path
                    ));
                }
                continue;
            }
            if self.hooks.waiting.len() >= QUEUE {
                self.log.warn(format!(
                    "on_webhook: {}: dropped a delivery; {QUEUE} already wait",
                    fired.path
                ));
                continue;
            }
            self.hooks.waiting.push_back(fired);
        }
        // A window that ended while the queue is full stays, bounded as the
        // open ones are and still taking newer deliveries, until there is room.
        let mut ended = self
            .hooks
            .coalescing
            .iter()
            .filter(|(_, (ends, _))| *ends <= now)
            .map(|(slot, (ends, _))| (*ends, slot.clone()))
            .collect::<Vec<_>>();
        ended.sort();
        let room = QUEUE.saturating_sub(self.hooks.waiting.len());
        for (_, slot) in ended.into_iter().take(room) {
            if let Some((_, fired)) = self.hooks.coalescing.remove(&slot) {
                self.hooks.waiting.push_back(fired);
            }
        }
        let waiting = std::mem::take(&mut self.hooks.waiting);
        for fired in waiting {
            if self.live.contains_key(&fired.path) {
                self.hooks.waiting.push_back(fired);
                continue;
            }
            let same = self.loaded.get(&fired.path).is_some_and(|script| {
                script
                    .plan
                    .triggers
                    .get(fired.trigger)
                    .is_some_and(|trigger| {
                        trigger.name.as_deref() == Some(fired.hook.name.as_str())
                            && matches!(trigger.schedule, Schedule::Webhook(_))
                    })
            });
            if !same {
                self.log.warn(format!(
                    "on_webhook: {}: the trigger changed before its delivery ran",
                    fired.path
                ));
                continue;
            }
            self.start_hook(fired);
        }
    }

    /// The key and window of a delivery whose trigger coalesces.
    fn coalesce_key(&self, fired: &Fired) -> Option<(String, u64)> {
        let trigger = self
            .loaded
            .get(&fired.path)?
            .plan
            .triggers
            .get(fired.trigger)?;
        let Schedule::Webhook(webhook) = &trigger.schedule else {
            return None;
        };
        let coalesce = webhook.coalesce.as_ref()?;
        let key = lookup(&fired.hook.data, &coalesce.key)
            .and_then(as_text)
            .unwrap_or_default();
        Some((key, coalesce.window))
    }

    fn start_hook(&mut self, fired: Fired) {
        let Fired {
            path,
            trigger,
            hook,
        } = fired;
        let extra = super::Extra {
            task: None,
            hook: Some(hook),
        };
        self.start_with_task(&path, trigger, Reason::Webhook, None, None, extra);
    }
}
