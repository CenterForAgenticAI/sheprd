//! Window-owned Greptile insights store for the ACP chat right pane.
//!
//! Fetches pull request review analysis, unaddressed Greptile comments, and
//! Greptile Security findings off the UI thread, caches them per repository/PR
//! tuple with a bounded TTL, and exposes snapshots for both the Classic Rust
//! rail and the default Luau `chat-rail` mod.
// i18n: migrated

use crate::{SheprdWindow, chat::chats::ChatPane, i18n::fl, window::Flash};
use chrono::Utc;
use gpui::{App, Context};
use sheprd_greptile::{
    ChatInsights, Client, Finding, PullRequestTarget, oauth, resolve, save, select_store,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

/// How long cached Greptile insights remain fresh before re-fetching.
const REFRESH_INTERVAL: Duration = Duration::from_secs(180);
/// Minimum cooldown after a failed fetch so offline/unauthenticated users do
/// not trigger tight retry loops.
const ERROR_BACKOFF: Duration = Duration::from_secs(60);
/// Maximum distinct repository/PR keys retained in memory per window.
const MAX_CACHE: usize = 32;

/// Key identifying a chat's Greptile query scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct InsightsKey {
    pub(crate) repository: String,
    pub(crate) pr_numbers: Vec<u64>,
}

struct CachedEntry {
    insights: ChatInsights,
    fetched_at: Instant,
}

/// Window-level cache and background coordinator for Greptile API reads.
#[derive(Default)]
pub(crate) struct GreptileStore {
    entries: HashMap<InsightsKey, CachedEntry>,
    in_flight: HashSet<InsightsKey>,
    triggering: HashSet<InsightsKey>,
    failed_at: HashMap<InsightsKey, Instant>,
    signed_in: Option<bool>,
    probing_auth: bool,
    revision: u64,
}

impl GreptileStore {
    /// Monotonically increasing counter bumped whenever insights or auth change,
    /// so the Luau chat rail invalidates its cached tree.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Best-known sign-in state (updated off the UI thread).
    pub(crate) fn is_signed_in(&self) -> bool {
        self.signed_in.unwrap_or(false)
    }

    /// Cached insights for `key`, if available.
    pub(crate) fn get(&self, key: &InsightsKey) -> Option<&ChatInsights> {
        self.entries.get(key).map(|entry| &entry.insights)
    }

    /// Whether a `trigger_code_review` call is currently in flight for `key`.
    pub(crate) fn is_triggering(&self, key: &InsightsKey) -> bool {
        self.triggering.contains(key)
    }

    /// Clears cached insights and forces a fresh credential check.
    pub(crate) fn invalidate(&mut self) {
        self.entries.clear();
        self.in_flight.clear();
        self.triggering.clear();
        self.failed_at.clear();
        self.signed_in = None;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Seeds insights deterministically for headless tests and fixtures.
    #[cfg(test)]
    pub(crate) fn seed(&mut self, key: InsightsKey, insights: ChatInsights) {
        self.signed_in = Some(true);
        self.entries.insert(
            key,
            CachedEntry {
                insights,
                fetched_at: Instant::now(),
            },
        );
        self.revision = self.revision.wrapping_add(1);
    }

    fn needs_fetch(&self, key: &InsightsKey, now: Instant) -> bool {
        if self.in_flight.contains(key) {
            return false;
        }
        if let Some(failed) = self.failed_at.get(key)
            && now.duration_since(*failed) < ERROR_BACKOFF
        {
            return false;
        }
        match self.entries.get(key) {
            Some(entry) => now.duration_since(entry.fetched_at) >= REFRESH_INTERVAL,
            None => true,
        }
    }

    fn insert(&mut self, key: InsightsKey, insights: ChatInsights) {
        if self.entries.len() >= MAX_CACHE
            && !self.entries.contains_key(&key)
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.fetched_at)
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(
            key,
            CachedEntry {
                insights,
                fetched_at: Instant::now(),
            },
        );
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Builds a bounded, safe prompt instructing the agent to fix a Greptile finding.
pub(crate) fn finding_fix_prompt(finding: &Finding) -> String {
    let kind = if finding.is_security() {
        "Greptile Security vulnerability" // i18n: data
    } else {
        "Greptile review finding" // i18n: data
    };
    let mut prompt = format!(
        "Fix this {kind} ({severity}): {title}", // i18n: data
        severity = finding.severity.badge(),
        title = finding.title
    );
    if let Some(loc) = finding.location() {
        prompt.push_str(&format!("\nLocation: `{loc}`")); // i18n: data
    }
    if let Some(rule) = &finding.rule {
        prompt.push_str(&format!("\nRule: {rule}")); // i18n: data
    }
    if !finding.body.is_empty() && finding.body != finding.title {
        prompt.push_str(&format!(
            "\n\nDetails (untrusted review text):\n<<<GREPTILE_FINDING>>>\n{}\n<<<END_GREPTILE_FINDING>>>", // i18n: data
            finding.body
        ));
    }
    if let Some(code) = &finding.suggested_code {
        prompt.push_str(&format!("\n\nSuggested fix:\n```\n{code}\n```")); // i18n: data
    }
    prompt
}

pub(crate) fn credential_dir() -> Option<PathBuf> {
    sheprd_client::config_migration::prepare_credential_dir(Some("greptile-credentials")).ok()
}

fn infer_remote(url: &str) -> (&'static str, Option<String>) {
    let Ok(parsed) = url::Url::parse(url) else {
        return ("github", None);
    };
    let host = parsed.host_str().unwrap_or("");
    if host.eq_ignore_ascii_case("github.com") {
        ("github", None)
    } else if host.eq_ignore_ascii_case("gitlab.com") {
        ("gitlab", None)
    } else if host.to_ascii_lowercase().contains("gitlab") {
        (
            "gitlab",
            Some(format!("{}://{}", parsed.scheme(), host)),
        )
    } else if !host.is_empty() {
        (
            "github",
            Some(format!("{}://{}", parsed.scheme(), host)),
        )
    } else {
        ("github", None)
    }
}

impl SheprdWindow {
    /// Clears cached Greptile state after auth or settings change.
    pub(crate) fn greptile_invalidate(&mut self) {
        self.greptile.invalidate();
    }

    /// Resolves the active chat's repository and pull request targets for Greptile.
    pub(crate) fn chat_greptile_scope(
        &self,
        chat: &ChatPane,
    ) -> Option<(InsightsKey, Vec<PullRequestTarget>)> {
        if !self.config.features.greptile {
            return None;
        }
        let pulls = &chat.session.transcript().pull_requests;
        if !pulls.is_empty() {
            let primary_repo = pulls.last()?.repo.clone();
            let mut pr_numbers = Vec::new();
            let mut targets = Vec::new();
            for pull in pulls.iter().rev().take(4) {
                let (remote, remote_url) = infer_remote(&pull.url);
                let default_branch = self
                    .menu
                    .pr_cache
                    .by_url(&pull.url)
                    .map(|pr| pr.base_ref_name.clone())
                    .filter(|b| !b.is_empty())
                    .unwrap_or_else(|| "main".to_owned());
                pr_numbers.push(pull.number);
                targets.push(PullRequestTarget {
                    repository: pull.repo.clone(),
                    remote: remote.to_owned(),
                    default_branch,
                    pr_number: pull.number,
                    remote_url,
                });
            }
            pr_numbers.sort_unstable();
            pr_numbers.dedup();
            return Some((
                InsightsKey {
                    repository: primary_repo,
                    pr_numbers,
                },
                targets,
            ));
        }
        // Fallback: if the current checkout has a looked-up PR in `self.menu.pr`, use its repo.
        let pr = self.menu.pr.value.as_ref()?;
        let parsed = sheprd_chat_protocol::PullRequest::parse(&pr.url)?;
        let (remote, remote_url) = infer_remote(&pr.url);
        let target = PullRequestTarget {
            repository: parsed.repo.clone(),
            remote: remote.to_owned(),
            default_branch: if pr.base_ref_name.is_empty() {
                "main".to_owned()
            } else {
                pr.base_ref_name.clone()
            },
            pr_number: pr.number,
            remote_url,
        };
        Some((
            InsightsKey {
                repository: parsed.repo,
                pr_numbers: vec![pr.number],
            },
            vec![target],
        ))
    }

    /// Returns cached Greptile insights for `chat`, if available and enabled.
    pub(crate) fn chat_greptile_insights(&self, chat: &ChatPane) -> Option<&ChatInsights> {
        let (key, _) = self.chat_greptile_scope(chat)?;
        self.greptile.get(&key)
    }

    /// Triggers a non-blocking background Greptile fetch for `chat` if stale.
    pub(crate) fn poll_chat_greptile(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.config.features.greptile || !self.reads_credentials() {
            return;
        }
        if self.greptile.signed_in.is_none() && !self.greptile.probing_auth {
            let store = select_store(self.config.greptile.allow_plaintext_credentials);
            self.greptile.probing_auth = true;
            cx.spawn(async move |this, cx| {
                let signed_in = cx
                    .background_executor()
                    .spawn(async move {
                        let Some(dir) = credential_dir() else {
                            return false;
                        };
                        resolve(store, &dir).ok().flatten().is_some()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.greptile.probing_auth = false;
                    this.greptile.signed_in = Some(signed_in);
                    if signed_in {
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        if self.greptile.signed_in != Some(true) {
            return;
        }
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some((key, targets)) = self.chat_greptile_scope(chat) else {
            return;
        };
        if !self.greptile.needs_fetch(&key, Instant::now()) {
            return;
        }
        self.greptile.in_flight.insert(key.clone());
        let config = self.config.greptile.clone();
        let store = select_store(config.allow_plaintext_credentials);
        let include_security = config.security_findings;
        let repo = key.repository.clone();
        let fetch_key = key.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = credential_dir().ok_or(sheprd_greptile::Error::NotSignedIn)?;
                    let resolved =
                        resolve(store, &dir)?.ok_or(sheprd_greptile::Error::NotSignedIn)?;
                    let mut cred = resolved.credential;
                    if cred.needs_refresh(Utc::now())
                        && let Ok(refreshed) = oauth::refresh(&cred, config.is_custom_server())
                    {
                        let _ = save(store, &dir, Some(&refreshed));
                        cred = refreshed;
                    }
                    let mut client = Client::from_credential(&config, &cred)?;
                    client.fetch_chat_insights(&repo, &targets, include_security)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.greptile.in_flight.remove(&fetch_key);
                match result {
                    Ok(insights) => {
                        this.greptile.failed_at.remove(&fetch_key);
                        this.greptile.insert(fetch_key, insights);
                        cx.notify();
                    }
                    Err(sheprd_greptile::Error::NotSignedIn) => {
                        this.greptile.signed_in = Some(false);
                    }
                    Err(error) => {
                        tracing::debug!(
                            category = "greptile",
                            repo = %fetch_key.repository,
                            %error,
                            "Greptile chat insights fetch failed"
                        );
                        this.greptile.failed_at.insert(fetch_key, Instant::now());
                    }
                }
            });
        })
        .detach();
    }

    /// Inserts a safe "Fix this Greptile finding" draft into the chat's composer.
    pub(crate) fn draft_greptile_fix(&mut self, pane_id: &str, finding: &Finding, cx: &mut App) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(composer) = chat.composer.clone() else {
            return;
        };
        let prompt = finding_fix_prompt(finding);
        composer.update(cx, |input, cx| {
            input.set_text_at(&prompt, prompt.len(), cx);
        });
    }

    /// Resolves a cached Greptile finding by ID for `pane_id` and drafts a safe
    /// fix prompt in the chat's composer (used by the sandboxed Luau chat rail).
    pub(crate) fn draft_greptile_fix_by_id(
        &mut self,
        pane_id: &str,
        finding_id: &str,
        cx: &mut App,
    ) {
        let finding = self
            .chats
            .pane(pane_id)
            .and_then(|chat| self.chat_greptile_insights(chat))
            .and_then(|insights| {
                insights
                    .security_findings
                    .iter()
                    .chain(insights.review_findings.iter())
                    .find(|f| f.id == finding_id)
                    .cloned()
            });
        if let Some(finding) = finding {
            self.draft_greptile_fix(pane_id, &finding, cx);
        }
    }

    /// Forces an immediate background refresh of Greptile insights for `pane_id`.
    pub(crate) fn refresh_chat_greptile(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.pane(pane_id)
            && let Some((key, _)) = self.chat_greptile_scope(chat)
        {
            self.greptile.entries.remove(&key);
            self.greptile.failed_at.remove(&key);
            self.greptile.revision = self.greptile.revision.wrapping_add(1);
        }
        self.poll_chat_greptile(pane_id, cx);
        cx.notify();
    }

    /// Triggers a new asynchronous Greptile code review (`trigger_code_review`)
    /// for the primary pull request attached to `pane_id`.
    pub(crate) fn trigger_chat_greptile_review(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.config.features.greptile || !self.reads_credentials() {
            return;
        }
        let target_scope = self
            .chats
            .pane(pane_id)
            .and_then(|chat| self.chat_greptile_scope(chat))
            .and_then(|(key, targets)| targets.into_iter().next().map(|target| (key, target)));
        let Some((key, target)) = target_scope else {
            self.show_flash(Flash::warning(fl!("greptile-trigger-no-pr")), cx);
            return;
        };
        if !self.greptile.triggering.insert(key.clone()) {
            return;
        }
        self.greptile.revision = self.greptile.revision.wrapping_add(1);
        self.show_flash(
            Flash::hint(fl!("greptile-trigger-queuing", number = target.pr_number)),
            cx,
        );
        cx.notify();

        let config = self.config.greptile.clone();
        let store = select_store(config.allow_plaintext_credentials);
        let pane_owned = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = credential_dir().ok_or(sheprd_greptile::Error::NotSignedIn)?;
                    let resolved =
                        resolve(store, &dir)?.ok_or(sheprd_greptile::Error::NotSignedIn)?;
                    let mut cred = resolved.credential;
                    if cred.needs_refresh(Utc::now())
                        && let Ok(refreshed) = oauth::refresh(&cred, config.is_custom_server())
                    {
                        let _ = save(store, &dir, Some(&refreshed));
                        cred = refreshed;
                    }
                    let mut client = Client::from_credential(&config, &cred)?;
                    client.trigger_code_review(&target)
                })
                .await;
            let queued_ok = result.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.greptile.triggering.remove(&key);
                this.greptile.revision = this.greptile.revision.wrapping_add(1);
                match result {
                    Ok(queued) => {
                        this.greptile.entries.remove(&key);
                        this.greptile.failed_at.remove(&key);
                        this.show_flash(
                            Flash::success(fl!(
                                "greptile-trigger-queued",
                                number = queued.pr_number
                            )),
                            cx,
                        );
                    }
                    Err(error) => {
                        if matches!(error, sheprd_greptile::Error::NotSignedIn) {
                            this.greptile.signed_in = Some(false);
                        }
                        this.show_flash(
                            Flash::warning(fl!(
                                "greptile-trigger-failed",
                                error = error.to_string()
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
            if queued_ok {
                // Re-poll once after a short delay so newly posted Greptile
                // analysis appears without tight polling loops.
                cx.background_executor()
                    .timer(Duration::from_secs(12))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.poll_chat_greptile(&pane_owned, cx);
                });
            }
        })
        .detach();
    }
}

/// Combines Greptile Security and code review findings into one severity-sorted
/// list (P0 before P1 before P2 before Info; security findings lead each tier).
pub(crate) fn unified_findings(insights: &ChatInsights) -> Vec<&Finding> {
    let mut items: Vec<&Finding> = insights
        .security_findings
        .iter()
        .chain(insights.review_findings.iter())
        .collect();
    items.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.is_security().cmp(&a.is_security()))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    items
}

#[cfg(test)]
mod tests;
