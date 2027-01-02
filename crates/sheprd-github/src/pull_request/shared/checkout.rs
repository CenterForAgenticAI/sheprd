//! Reuse matching aliases without splitting the remaining GitHub query.
use super::{Reads, rate_error};
use crate::{
    ServerToken,
    pull_request::{
        Input, Result,
        batch::{Batch, answer_for},
        fetch::Target,
    },
};
use serde_json::Value;
use std::time::Duration;

pub(in crate::pull_request) struct Cached {
    pub input: Input,
    pub age: Duration,
    pub paused: Option<Duration>,
}

impl Reads<'_> {
    pub(in crate::pull_request) fn select(
        &mut self,
        targets: &mut Vec<(Input, Target)>,
        token: &ServerToken,
        cancelled: &impl Fn() -> bool,
        batch: &mut Batch,
    ) {
        let ids = targets
            .iter()
            .filter_map(|(_, t)| self.target(t))
            .collect::<Vec<_>>();
        self.acquire(ids, cancelled);
        self.use_answers(targets, token, cancelled, batch);
    }

    fn use_answers(
        &mut self,
        targets: &mut Vec<(Input, Target)>,
        token: &ServerToken,
        cancelled: &impl Fn() -> bool,
        batch: &mut Batch,
    ) {
        let paused = self.paused();
        targets.retain(|(input, target)| {
            if cancelled() {
                batch.deferred.push(input.clone());
                return false;
            }
            if let Some(id) = self.target(target) {
                if let Some((mut pr, age)) =
                    self.hit(id, |v| answer_for(v, target, token, cancelled, None))
                {
                    if let Some(pr) = &mut pr
                        && paused.is_some()
                    {
                        // A stale view is for display only.
                        pr.id.clear();
                        pr.merge_methods.clear();
                        pr.merge_state_status = crate::pull_request::MergeState::Unknown;
                    }
                    batch.cached.push(Cached {
                        input: input.clone(),
                        age,
                        paused,
                    });
                    batch.found.push((input.clone(), Ok(pr)));
                    return false;
                }
                if paused.is_none() && self.hits.contains_key(&id) {
                    self.fallback.push((input.clone(), target.clone()));
                }
                if self.waiting.contains(&id) && paused.is_none() {
                    batch.deferred.push(input.clone());
                    return false;
                }
            }
            if let Some(wait) = paused {
                batch.found.push((input.clone(), Err(rate_error(wait))));
                return false;
            }
            true
        });
    }

    /// On the first refusal the screen may have no in-memory answer yet.
    /// Retry only rate-limited aliases, with the same identity checks and no I/O to GitHub.
    pub(in crate::pull_request) fn restore(
        &mut self,
        batch: &mut Batch,
        token: &ServerToken,
        wait: Duration,
        cancelled: &impl Fn() -> bool,
    ) {
        self.pause(moonkit_github::UnixMillis(
            super::now()
                .0
                .saturating_add(wait.as_millis().min(86_400_000) as i64),
        ));
        let mut stale = std::mem::take(&mut self.fallback);
        stale.retain(|(input, _)| {
            batch.failed.iter().any(|(inputs, e)| {
                matches!(e, crate::Error::RateLimit { .. }) && inputs.contains(input)
            }) || batch
                .found
                .iter()
                .any(|(i, r)| i == input && matches!(r, Err(crate::Error::RateLimit { .. })))
        });
        let mut fallback = Batch::default();
        self.use_answers(&mut stale, token, cancelled, &mut fallback);
        let restored = |input: &Input| fallback.cached.iter().any(|hit| &hit.input == input);
        batch.found.retain(|(i, r)| r.is_ok() || !restored(i));
        for (inputs, _) in &mut batch.failed {
            inputs.retain(|i| !restored(i));
        }
        batch.failed.retain(|(inputs, _)| !inputs.is_empty());
        batch.cached.extend(fallback.cached);
        batch
            .found
            .extend(fallback.found.into_iter().filter(|(_, r)| r.is_ok()));
    }

    pub(in crate::pull_request) fn answer(
        &mut self,
        response: Value,
        target: &Target,
        token: &ServerToken,
        cancelled: &impl Fn() -> bool,
        pause: Option<&mut Option<Duration>>,
    ) -> Option<Result> {
        let result = answer_for(response.clone(), target, token, cancelled, pause);
        // A crowded branch requires an extra query. Its initial page alone
        // cannot reproduce the lookup. The same applies to stack layers.
        if let Some(Ok(pr)) = &result
            && !cancelled()
            && response["data"]["repository"]["pullRequests"]["pageInfo"]["hasNextPage"] != true
            && let Some(id) = self.target(target)
        {
            match pr {
                Some(pr) if pr.stack.is_none() => self.remember(id, pr, &response),
                None if matches!(target.ask, super::Ask::Branch { .. }) => {
                    self.publish(id, &response)
                }
                _ => {}
            }
        }
        result
    }
}
