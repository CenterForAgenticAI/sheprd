//! Window-owned review service insights for the ACP chat right pane.
//!
//! Each enabled review service (Greptile, a self-hosted reviewer, or any
//! server speaking the review protocol) is read off the UI thread for the
//! chat's pull requests: review analysis, unaddressed comments, and security
//! findings, cached per service and pull request tuple with a bounded TTL.
//! The rail shows them merged, for both the Classic Rust rail and the
//! default Luau `chat-rail` mod.
// i18n: migrated

mod merge;
mod prompt;
mod store;
mod threads;

pub(crate) use merge::{ChatReviews, MergedFinding};
pub(crate) use prompt::finding_fix_prompt;
pub(crate) use store::ReviewStore;

use crate::{SheprdWindow, chat::chats::ChatPane, i18n::fl, window::Flash};
use gpui::{App, Context};
use sheprd_review::{
    Capabilities, ChatInsights, Client, Finding, PullRequestTarget, ServiceConfig, resolve,
    resolve_fresh, select_store,
};
use std::{path::PathBuf, time::Duration, time::Instant};

/// Key identifying a chat's review query scope: its pull requests as
/// `(repository, number)`, primary first, in the order the chat lists them,
/// so two chats share cached insights only when they would also send Review
/// to the same pull request.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct InsightsKey {
    pub(crate) pulls: Vec<(String, u64)>,
    // A push or a change to GitHub's thread counts invalidates the snapshot
    // even within the ordinary polling interval.
    revisions: Vec<Option<(String, u64, u64)>>,
}

impl InsightsKey {
    /// The repository of the primary pull request.
    pub(crate) fn repository(&self) -> &str {
        self.pulls.first().map_or("", |(repo, _)| repo)
    }
}

/// The directory of the private credentials file, when the keyring is not used.
pub(crate) fn credential_dir() -> Option<PathBuf> {
    sheprd_client::config_migration::prepare_credential_dir(Some("greptile-credentials")).ok()
}

/// A client for `service`'s saved or environment credential, its OAuth token
/// renewed first when it is about to expire. Blocks; run it off the UI thread.
pub(crate) fn fresh_client(
    service: &ServiceConfig,
    store: sheprd_credentials::Store,
) -> sheprd_review::Result<Client> {
    let dir = credential_dir().ok_or(sheprd_review::Error::NotSignedIn)?;
    let resolved = resolve_fresh(store, &dir, &service.id, service.is_custom_server())?
        .ok_or(sheprd_review::Error::NotSignedIn)?;
    Client::from_credential(service, &resolved.credential)
}

/// Reads `service`'s insights and what it offers. Blocks.
fn fetch(
    service: &ServiceConfig,
    store: sheprd_credentials::Store,
    targets: &[(PullRequestTarget, threads::Need)],
    repository: &str,
    tokens: Option<sheprd_github::Tokens>,
) -> sheprd_review::Result<(ChatInsights, Capabilities)> {
    let mut client = fresh_client(service, store)?;
    let capabilities = client.capabilities()?;
    let asked: Vec<_> = targets.iter().map(|(target, _)| target.clone()).collect();
    let mut insights = client.fetch_chat_insights(repository, &asked, service.security_findings)?;
    if !service.is_custom_server() {
        threads::reconcile(&mut insights, targets, tokens.as_ref());
    }
    Ok((insights, capabilities))
}

impl SheprdWindow {
    fn reviews_enabled(&self) -> bool {
        self.config.features.review_services
    }

    fn credential_store(&self) -> sheprd_credentials::Store {
        select_store(self.config.reviews.allow_plaintext_credentials)
    }

    /// Clears cached review state after a sign-in or settings change.
    pub(crate) fn reviews_invalidate(&mut self) {
        self.review_services.invalidate();
    }

    /// A review service sign-in changed: every main window, each with its
    /// own store, forgets what it cached and checks the credentials again.
    /// Like [`Self::refresh_all_orchestrators`], it runs outside any window's
    /// update.
    pub(crate) fn reviews_invalidate_all(cx: &mut App) {
        let windows: Vec<_> = crate::window::main_window::MainWindow::all(cx)
            .into_iter()
            .collect();
        for handle in windows {
            let _ = handle.update(cx, |window, _, cx| {
                window.reviews_invalidate();
                cx.notify();
            });
        }
    }

    /// Resolves the chat's repository and pull request targets.
    pub(crate) fn chat_review_scope(
        &self,
        chat: &ChatPane,
    ) -> Option<(InsightsKey, Vec<PullRequestTarget>)> {
        if !self.reviews_enabled() {
            return None;
        }
        // Match the rail's branch PR even when the transcript never recorded it.
        // It comes first because the Review button targets the first PR.
        let own = self.chat_own_pull_request(chat);
        let others = chat
            .session
            .transcript()
            .mentioned_pull_requests(own.as_ref())
            .filter(|pull| !pull.only_viewed());
        let mut key = InsightsKey {
            pulls: Vec::new(),
            revisions: Vec::new(),
        };
        let mut targets = Vec::new();
        for pull in own.iter().chain(others).take(4) {
            let cached = self.menu.pr_cache.by_url(&pull.url);
            key.revisions.push(cached.as_ref().map(|pr| {
                (
                    pr.head_ref_oid.clone(),
                    pr.review_threads_total,
                    pr.review_threads_unresolved,
                )
            }));
            let default_branch = cached
                .map(|pr| pr.base_ref_name.clone())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "main".to_owned());
            key.pulls.push((pull.repo.clone(), pull.number));
            targets.push(PullRequestTarget {
                repository: pull.repo.clone(),
                remote: "github".to_owned(), // i18n: data
                default_branch,
                pr_number: pull.number,
                remote_url: None,
            });
        }
        if targets.is_empty() {
            return None;
        }
        Some((key, targets))
    }

    /// The chat's review across every enabled service and any worktree-scoped
    /// agent review reports, with its pull requests when present.
    pub(crate) fn chat_reviews<'a>(
        &'a self,
        chat: &'a ChatPane,
    ) -> Option<(ChatReviews<'a>, Vec<PullRequestTarget>, Option<InsightsKey>)> {
        let local = &chat.session.transcript().worktree_reviews;
        if let Some((key, targets)) = self.chat_review_scope(chat) {
            let reviews = self.review_services.chat_with_local(Some(&key), local);
            return Some((reviews, targets, Some(key)));
        }
        if !local.is_empty() {
            let reviews = self.review_services.chat_with_local(None, local);
            return Some((reviews, Vec::new(), None));
        }
        None
    }

    /// How fresh each target's threads have to be: the less can change
    /// unnoticed, the longer GitHub's last answer stands.
    fn with_thread_needs(
        &self,
        key: &InsightsKey,
        targets: Vec<PullRequestTarget>,
    ) -> Vec<(PullRequestTarget, threads::Need)> {
        let revisions = key.revisions.iter().cloned().chain(std::iter::repeat(None));
        targets
            .into_iter()
            .zip(revisions)
            .map(|(target, revision)| {
                let url = format!(
                    "https://github.com/{}/pull/{}",
                    target.repository, target.pr_number
                );
                let settled = self.menu.pr_cache.by_url(&url).is_some_and(|pr| {
                    use crate::pull_request::State;
                    matches!(pr.state, State::Merged | State::Closed)
                });
                let covered = self
                    .nudges
                    .covered()
                    .is_some_and(|repos| sheprd_chat_protocol::nudge::covers_pull(repos, &url));
                (target, threads::Need::new(revision, settled, covered))
            })
            .collect()
    }

    /// Starts background reads for `chat`'s services that are stale, after
    /// checking which services have a credential.
    pub(crate) fn poll_chat_reviews(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.reviews_enabled() || !self.reads_credentials() {
            return;
        }
        self.review_services.sync(&self.config.reviews);
        let store = self.credential_store();
        let generation = self.review_services.generation();
        let scope = self
            .chats
            .pane(pane_id)
            .and_then(|chat| self.chat_review_scope(chat));
        let now = Instant::now();
        let mut probes = Vec::new();
        let mut fetches = Vec::new();
        for state in self.review_services.services_mut() {
            if state.signed_in.is_none() {
                if !state.probing_auth {
                    state.probing_auth = true;
                    probes.push(state.config.id.clone());
                }
                continue;
            }
            if state.signed_in != Some(true) {
                continue;
            }
            let Some((key, targets)) = &scope else {
                continue;
            };
            if !state.needs_fetch(key, now) {
                continue;
            }
            state.in_flight.insert(key.clone());
            fetches.push((state.config.clone(), key.clone(), targets.to_vec()));
        }
        for id in probes {
            cx.spawn(async move |this, cx| {
                let probe_id = id.clone();
                let signed_in = cx
                    .background_executor()
                    .spawn(async move {
                        let Some(dir) = credential_dir() else {
                            return false;
                        };
                        resolve(store, &dir, &probe_id).ok().flatten().is_some()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if !this.review_services.is_current(generation) {
                        return;
                    }
                    if let Some(state) = this.review_services.service_mut(&id) {
                        state.probing_auth = false;
                        state.signed_in = Some(signed_in);
                    }
                    this.review_services.bump();
                    cx.notify();
                });
            })
            .detach();
        }
        if !fetches.is_empty() {
            self.review_services.bump();
            cx.notify();
        }
        for (service, key, targets) in fetches {
            let targets = self.with_thread_needs(&key, targets);
            let tokens = self.pr_tokens();
            let id = service.id.clone();
            cx.spawn(async move |this, cx| {
                let repo = key.repository().to_owned();
                let result = cx
                    .background_executor()
                    .spawn(async move { fetch(&service, store, &targets, &repo, tokens) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if !this.review_services.is_current(generation) {
                        return;
                    }
                    let changed = this
                        .review_services
                        .service_mut(&id)
                        .is_some_and(|state| state.finish_fetch(key, result));
                    if changed {
                        this.review_services.bump();
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Inserts a safe fix prompt for `finding`, which `source` reported,
    /// into the chat's composer.
    pub(crate) fn draft_review_fix(
        &mut self,
        pane_id: &str,
        finding: &Finding,
        source: &str,
        cx: &mut App,
    ) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(composer) = chat.composer.clone() else {
            return;
        };
        let prompt = finding_fix_prompt(finding, source);
        composer.update(cx, |input, cx| {
            input.set_text_at(&prompt, prompt.len(), cx);
        });
    }

    /// Resolves a cached finding by its `service:finding` id for `pane_id`
    /// and drafts a safe fix prompt in the chat's composer (used by the
    /// sandboxed Luau chat rail). A bare finding id, as mods written before
    /// review services send, matches the first service that has it.
    pub(crate) fn draft_review_fix_by_id(&mut self, pane_id: &str, qualified: &str, cx: &mut App) {
        let found = self
            .chats
            .pane(pane_id)
            .and_then(|chat| self.chat_reviews(chat))
            .and_then(|(reviews, _, _)| {
                let merged = reviews
                    .findings
                    .iter()
                    .find(|m| m.qualified_id() == qualified || m.finding.id == qualified)?;
                let source = merged
                    .names
                    .first()
                    .map(|name| name.as_ref())
                    .unwrap_or(merged.service.as_ref());
                Some((merged.finding.clone().into_owned(), source.to_owned()))
            });
        if let Some((finding, source)) = found {
            self.draft_review_fix(pane_id, &finding, &source, cx);
        }
    }

    pub(crate) fn draft_all_review_fixes(
        &mut self,
        pane_id: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some((reviews, _, _)) = self.chat_reviews(chat) else {
            return;
        };
        if !reviews.can_fix_all() {
            return;
        }
        let Some(composer) = &chat.composer else {
            return;
        };
        let draft = composer.read(cx).text();
        let used = if draft.trim().is_empty() {
            0
        } else {
            draft.len() + 2
        };
        let budget = sheprd_chat_protocol::MAX_PROMPT_SIZE.saturating_sub(used);
        if let Some(prompt) = prompt::all_fixes(&reviews.findings, budget) {
            self.draft_chat_prompt(pane_id, &prompt, window, cx);
        } else {
            self.show_flash(Flash::warning(fl!("chat-prompt-too-long")), cx);
        }
    }

    /// Toggles every local worktree agent review finding represented by
    /// `resolve_id` (comma-separated `report_id:finding_id` pairs) between
    /// open and resolved. If any represented finding is open, all are marked
    /// resolved; otherwise all are reopened.
    pub(crate) fn toggle_local_review_resolved(
        &mut self,
        pane_id: &str,
        resolve_id: &str,
        cx: &mut Context<Self>,
    ) {
        let pairs: Vec<(String, String)> = resolve_id
            .split(',')
            .filter_map(|part| {
                let (report_id, finding_id) = part.split_once(':')?;
                Some((report_id.to_owned(), finding_id.to_owned()))
            })
            .collect();
        if pairs.is_empty() {
            return;
        }
        let existing: Vec<(String, String, sheprd_chat_protocol::ReviewStatus)> = self
            .chats
            .pane(pane_id)
            .map(|chat| {
                let reports = &chat.session.transcript().worktree_reviews;
                pairs
                    .into_iter()
                    .filter_map(|(report_id, finding_id)| {
                        let status = reports
                            .iter()
                            .find(|r| r.id == report_id)?
                            .findings
                            .iter()
                            .find(|f| f.id == finding_id)
                            .map(|f| f.status)?;
                        Some((report_id, finding_id, status))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if existing.is_empty() {
            return;
        }
        let status = if existing
            .iter()
            .any(|(_, _, s)| *s == sheprd_chat_protocol::ReviewStatus::Open)
        {
            sheprd_chat_protocol::ReviewStatus::Resolved
        } else {
            sheprd_chat_protocol::ReviewStatus::Open
        };
        for (report_id, finding_id, _) in existing {
            self.chat_send(
                pane_id,
                sheprd_chat_protocol::Command::SetWorktreeReviewStatus {
                    report_id,
                    finding_id,
                    status,
                },
                cx,
            );
        }
    }

    /// Clears all local worktree agent review reports for `pane_id`'s worktree.
    pub(crate) fn clear_local_reviews(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .chats
            .pane(pane_id)
            .map(|chat| {
                chat.session
                    .transcript()
                    .worktree_reviews
                    .iter()
                    .map(|r| r.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for id in ids {
            self.chat_send(
                pane_id,
                sheprd_chat_protocol::Command::RemoveWorktreeReview { id },
                cx,
            );
        }
    }

    /// Forces an immediate background refresh of `pane_id`'s reviews.
    pub(crate) fn refresh_chat_reviews(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.pane(pane_id)
            && let Some((key, _)) = self.chat_review_scope(chat)
        {
            for (repo, number) in &key.pulls {
                threads::THREADS.forget(repo, *number);
            }
            for state in self.review_services.services_mut() {
                state.forget(&key);
                // A sign-in made since the last check counts: look again.
                if state.signed_in == Some(false) {
                    state.signed_in = None;
                }
            }
            self.review_services.bump();
        }
        self.poll_chat_reviews(pane_id, cx);
        cx.notify();
    }

    /// Queues a new review (`trigger_code_review`) of the primary pull
    /// request attached to `pane_id` on every signed-in service that offers
    /// reviews.
    pub(crate) fn trigger_chat_review(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.reviews_enabled() || !self.reads_credentials() {
            return;
        }
        let target_scope = self
            .chats
            .pane(pane_id)
            .and_then(|chat| self.chat_review_scope(chat))
            .and_then(|(key, targets)| targets.into_iter().next().map(|target| (key, target)));
        let Some((key, target)) = target_scope else {
            self.show_flash(Flash::warning(fl!("reviews-trigger-no-pr")), cx);
            return;
        };
        if self.review_services.is_triggering(&key) {
            return;
        }
        let services: Vec<ServiceConfig> = self
            .review_services
            .services_mut()
            .iter_mut()
            .filter(|state| state.can_review())
            .map(|state| {
                state.triggering.insert(key.clone());
                state.config.clone()
            })
            .collect();
        if services.is_empty() {
            self.show_flash(Flash::warning(fl!("reviews-trigger-no-service")), cx);
            return;
        }
        self.review_services.bump();
        self.show_flash(
            Flash::hint(fl!("reviews-trigger-queuing", number = target.pr_number)),
            cx,
        );
        cx.notify();
        let generation = self.review_services.generation();
        let store = self.credential_store();
        for service in services {
            self.trigger_on(
                service,
                key.clone(),
                target.clone(),
                store,
                generation,
                pane_id,
                cx,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_on(
        &mut self,
        service: ServiceConfig,
        key: InsightsKey,
        target: PullRequestTarget,
        store: sheprd_credentials::Store,
        generation: u64,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) {
        let pane_owned = pane_id.to_owned();
        let id = service.id.clone();
        let name = service.display_name().to_owned();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut client = fresh_client(&service, store)?;
                    client.trigger_code_review(&target)
                })
                .await;
            let queued_ok = result.is_ok();
            let _ = this.update(cx, |this, cx| {
                // The flash still reports what the service answered; only the
                // store ignores a request from before the last invalidation.
                let current = this.review_services.is_current(generation);
                if current && let Some(state) = this.review_services.service_mut(&id) {
                    state.triggering.remove(&key);
                    match &result {
                        Ok(_) => state.forget(&key),
                        Err(sheprd_review::Error::NotSignedIn) => state.signed_in = Some(false),
                        Err(_) => {}
                    }
                }
                if current {
                    this.review_services.bump();
                }
                let flash = match result {
                    Ok(queued) => Flash::success(fl!(
                        "reviews-trigger-queued",
                        service = name.clone(),
                        number = queued.pr_number
                    )),
                    Err(error) => Flash::warning(fl!(
                        "reviews-trigger-failed",
                        service = name.clone(),
                        error = error.to_string()
                    )),
                };
                this.show_flash(flash, cx);
                cx.notify();
            });
            if queued_ok {
                // Re-poll once after a short delay so newly posted analysis
                // appears without tight polling loops.
                cx.background_executor()
                    .timer(Duration::from_secs(12))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.poll_chat_reviews(&pane_owned, cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
