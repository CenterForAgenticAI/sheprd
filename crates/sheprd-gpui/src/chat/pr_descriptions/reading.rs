//! Fills the descriptions ahead of anyone asking: their text as pull
//! requests change, the pictures of those a chat on screen is about, and
//! the page of its branch's own one, laid out before it is opened. One text
//! request and one description's pictures are read at a time, app-wide.

use super::{Descriptions, Kept, Page, Saved, fetch, key};
use crate::{
    SheprdWindow,
    chat::{
        rail_pulls::{chat_urls, parts},
        visual::{MathStyle, reduced},
    },
    github::{Server, ServerToken, Tokens},
};
use gpui::{App, Context};
use sheprd_chat_protocol::github_calls;
use sheprd_github::pull_request::{Address, DESCRIPTIONS, Description, descriptions};
use std::{
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

/// How often the pull requests are looked over for changes.
const SWEEP: Duration = Duration::from_secs(1);
/// How soon one that keeps changing is read again: each push and comment
/// counts as a change, and GitHub allows each person only so many requests.
pub(super) const AGAIN: Duration = Duration::from_secs(60);
/// The first wait after a failed read, doubled for each one after.
pub(super) const RETRY: Duration = Duration::from_secs(60);
/// The wait before a picture is asked for again after the network failed.
pub(super) const PICTURE_RETRY: Duration = Duration::from_secs(5 * 60);
/// Chats whose own pull request is laid out ahead: those side by side.
const LAID_OUT: usize = 2;

/// A pull request whose description may be read, and when its status says
/// it changed.
#[derive(Debug, PartialEq)]
pub(super) struct Candidate {
    /// The account that reads it.
    pub(super) account: String,
    /// How much slower than usual that account may ask.
    pub(super) stretch: f32,
    pub(super) updated_at: String,
    pub(super) url: String,
}

/// The account that reads `url`, and its name.
fn reader(tokens: &Tokens, url: &str) -> Option<(ServerToken, String)> {
    let (owner, ..) = parts(url)?;
    let (token, account) = tokens.reader(&Server::GitHub, &owner)?;
    Some((token.clone(), account.to_owned()))
}

impl Descriptions {
    /// The next descriptions to read in one request: the first due, with
    /// others of its owner, which one account reads. One that failed is
    /// asked for alone, so it cannot fail the rest again.
    pub(super) fn next(&self, candidates: &[Candidate], now: Instant) -> Vec<String> {
        let failed = |url: &str| {
            self.attempts
                .get(&key(url))
                .is_some_and(|attempt| attempt.failures > 0)
        };
        let owner = |url: &str| parts(url).map(|(owner, ..)| owner.to_ascii_lowercase());
        // One on screen is usually among the open ones too.
        let mut seen = HashSet::new();
        let mut due = candidates
            .iter()
            .filter(|candidate| {
                self.paused
                    .get(&candidate.account)
                    .is_none_or(|until| now >= *until)
                    && self.due(
                        &candidate.url,
                        &candidate.updated_at,
                        candidate.stretch,
                        now,
                    )
            })
            .filter(|candidate| seen.insert(key(&candidate.url)))
            .map(|candidate| candidate.url.as_str());
        let Some(first) = due.next() else {
            return Vec::new();
        };
        let mut next = vec![first.to_owned()];
        if !failed(first) {
            let same = due.filter(|url| !failed(url) && owner(url) == owner(first));
            next.extend(same.take(DESCRIPTIONS - 1).map(str::to_owned));
        }
        next
    }
}

impl SheprdWindow {
    /// Reads what changed and lays out what may be opened next, for the
    /// chats in `panes`, which are on screen.
    pub(crate) fn poll_pr_descriptions(&mut self, panes: &[String], cx: &mut Context<Self>) {
        let own: Vec<String> = panes
            .iter()
            .filter_map(|pane| self.chat_own_pull_request(self.chats.pane(pane)?))
            .map(|pull| pull.url)
            .collect();
        for url in own.iter().take(LAID_OUT) {
            Descriptions::page(url, cx);
        }
        for url in self.open_pr_descriptions() {
            Descriptions::page(&url, cx);
        }
        self.prepare_pr_pages(cx);
        let now = Instant::now();
        let ready = Descriptions::update(cx, |this| {
            let ready = this.reads
                && this
                    .swept
                    .is_none_or(|swept| now.saturating_duration_since(swept) >= SWEEP);
            if ready {
                this.swept = Some(now);
            }
            ready
        });
        if ready {
            self.read_pr_descriptions(panes, own, now, cx);
        }
    }

    fn read_pr_descriptions(
        &mut self,
        panes: &[String],
        own: Vec<String>,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        // What is on screen comes first, whatever its state, then every
        // open one. Merged ones elsewhere wait until a chat shows them.
        let mut shown = own;
        for pane in panes {
            if let Some(chat) = self.chats.pane(pane) {
                shown.extend(chat_urls(chat));
            }
        }
        let listed = self.menu.pr_cache.listed();
        let mut known: Vec<(String, String)> = shown
            .iter()
            .map(|url| {
                let updated_at = self
                    .rail_pull_request(url)
                    .map(|pr| pr.updated_at.clone())
                    .unwrap_or_default();
                (url.clone(), updated_at)
            })
            .collect();
        let open = listed.into_iter().filter(|pr| pr.open);
        known.extend(open.map(|pr| (pr.url, pr.updated_at)));
        // Without an account for its owner, or while GitHub refuses that
        // account, none can be read.
        let Some(tokens) = self.pr_tokens() else {
            return;
        };
        let candidates: Vec<Candidate> = known
            .into_iter()
            .filter_map(|(url, updated_at)| {
                let (owner, ..) = parts(&url)?;
                let (_, account) = tokens.reader(&Server::GitHub, &owner)?;
                let pace = github_calls::glance(Some(account));
                pace.refused.is_none().then(|| Candidate {
                    account: account.to_owned(),
                    stretch: pace.stretch,
                    updated_at,
                    url,
                })
            })
            .collect();
        let next = Descriptions::update(cx, |this| {
            if this.reading_text {
                return Vec::new();
            }
            let next = this.next(&candidates, now);
            this.reading_text = !next.is_empty();
            next
        });
        self.start_text(next, &tokens, cx);
        self.start_pictures(&shown, &tokens, cx);
    }

    fn start_text(&mut self, urls: Vec<String>, tokens: &Tokens, cx: &mut Context<Self>) {
        let reader = urls.first().and_then(|url| reader(tokens, url));
        let Some((token, account)) = reader else {
            if !urls.is_empty() {
                Descriptions::update(cx, |this| this.reading_text = false);
            }
            return;
        };
        let asked: Vec<Address> = urls
            .iter()
            .filter_map(|url| parts(url))
            .map(|(owner, repo, number)| Address {
                owner,
                repo,
                number,
            })
            .collect();
        let read = cx.background_executor().spawn(async move {
            let mut cooldown = None;
            let found = descriptions(&asked, &token, &mut cooldown);
            (found, cooldown)
        });
        cx.spawn(async move |this, cx| {
            let (found, cooldown) = read.await;
            let found = found
                .map_err(|error| tracing::debug!(%error, "Cannot read pull request descriptions"))
                .map(|found| {
                    found
                        .into_iter()
                        .map(|found| {
                            found
                                .map_err(|error| {
                                    tracing::debug!(%error, "Cannot read a description");
                                })
                                .ok()
                                .flatten()
                        })
                        .collect()
                })
                .ok();
            // Applied even when this window closed, so the slot frees.
            cx.update(|cx| {
                Descriptions::update(cx, |this| {
                    this.answered(&urls, &account, found, cooldown, Instant::now());
                });
            });
            let _ = this.update(cx, |this, cx| this.pr_descriptions_changed(cx));
        })
        .detach();
    }

    /// Reads the pictures of the first of `shown` that misses some.
    fn start_pictures(&mut self, shown: &[String], tokens: &Tokens, cx: &mut Context<Self>) {
        let Some(this) = cx.try_global::<Descriptions>() else {
            return;
        };
        if this.reading_pictures {
            return;
        }
        let Some(cache) = this.cache.clone() else {
            return;
        };
        let now = Instant::now();
        let missing = shown.iter().find_map(|url| {
            let kept = this.kept.get(&key(url))?;
            let (token, _) = reader(tokens, url)?;
            let missing = this.missing(kept, now);
            (!missing.is_empty()).then(|| (kept.url.clone(), token, missing))
        });
        let Some((url, token, missing)) = missing else {
            return;
        };
        Descriptions::update(cx, |this| this.reading_pictures = true);
        cx.spawn(async move |this, cx| {
            for (src, ask) in missing {
                let (token, cache) = (token.clone(), cache.clone());
                let saved = cx
                    .background_executor()
                    .spawn(async move { fetch::picture(&ask, &token, &cache) })
                    .await;
                cx.update(|cx| {
                    Descriptions::update(cx, |this| {
                        this.take_picture(&url, &src, saved, Instant::now());
                    });
                });
                let _ = this.update(cx, |this, cx| this.pr_descriptions_changed(cx));
            }
            cx.update(|cx| Descriptions::update(cx, |this| this.reading_pictures = false));
        })
        .detach();
    }

    /// Decodes the pictures and colors the code of the pages laid out, off
    /// the UI thread. What a page shows meanwhile keeps its place.
    pub(in crate::chat) fn prepare_pr_pages(&mut self, cx: &mut Context<Self>) {
        let Some(this) = cx.try_global::<Descriptions>() else {
            return;
        };
        let cache = this.cache.clone();
        let pages: Vec<(String, Rc<Page>)> = this.pages.clone();
        let style = MathStyle::of(&self.theme, &self.chat_font());
        for (at, page) in pages {
            for job in page.visuals.borrow_mut().jobs_within(1, &style) {
                let drawn = cx.background_executor().spawn(async move { job.run() });
                let page = page.clone();
                cx.spawn(async move |this, cx| {
                    let (id, ticket, drawn) = drawn.await;
                    page.visuals.borrow_mut().finish(id, ticket, drawn);
                    let _ = this.update(cx, |this, cx| {
                        let gone = page.visuals.borrow_mut().take_released();
                        for texture in gone {
                            cx.defer(move |cx| cx.drop_image(texture, None));
                        }
                        this.pr_descriptions_changed(cx);
                    });
                })
                .detach();
            }
            let undecoded = page.undecoded();
            let Some(cache) = cache.clone().filter(|_| !undecoded.is_empty()) else {
                continue;
            };
            if page.decoding.replace(true) {
                continue;
            }
            cx.spawn(async move |this, cx| {
                for (src, saved) in undecoded {
                    let cache = cache.clone();
                    let drawn = cx
                        .background_executor()
                        .spawn(async move {
                            let bytes = cache.get(&saved.media_id)?;
                            Some(reduced::decode(bytes).ok())
                        })
                        .await;
                    let missing = matches!(drawn, None | Some(None));
                    let broken = matches!(drawn, Some(None));
                    match drawn {
                        // Read again soon: the disk let it go.
                        None => page.lost(&src),
                        Some(drawn) => {
                            if let Some(texture) = page.decoded(&src, drawn) {
                                cx.update(|cx| cx.defer(move |cx| cx.drop_image(texture, None)));
                            }
                        }
                    }
                    if missing {
                        cx.update(|cx| {
                            Descriptions::update(cx, |this| {
                                if let Some(kept) = this.kept.get_mut(&at) {
                                    kept.pictures.remove(&src);
                                }
                                // Reading it again would only fail again.
                                if broken {
                                    this.refused.insert(src.clone(), None);
                                }
                            });
                        });
                    }
                    let _ = this.update(cx, |this, cx| this.pr_descriptions_changed(cx));
                }
                page.decoding.set(false);
            })
            .detach();
        }
    }

    /// Draws what shows a description again.
    fn pr_descriptions_changed(&mut self, cx: &mut Context<Self>) {
        self.prepare_pr_pages(cx);
        self.redraw_terminal(cx);
        cx.notify();
    }
}

impl Descriptions {
    /// Takes the answer to a request for `urls`, or that it failed as a
    /// whole. GitHub's pause holds every read; it is no fault of these, so
    /// they are due again as soon as it ends.
    pub(super) fn answered(
        &mut self,
        urls: &[String],
        account: &str,
        found: Option<Vec<Option<Description>>>,
        pause: Option<Duration>,
        now: Instant,
    ) {
        self.reading_text = false;
        if let Some(pause) = pause {
            self.paused.insert(account.to_owned(), now + pause);
            if found.is_none() {
                return;
            }
        }
        let mut found = found.unwrap_or_default().into_iter();
        for url in urls {
            self.take(url, found.next().flatten(), now);
        }
    }

    /// The pictures of `kept` to read, in order.
    pub(super) fn missing(&self, kept: &Kept, now: Instant) -> Vec<(String, fetch::Ask)> {
        let Some((owner, repo, _)) = parts(&kept.url) else {
            return Vec::new();
        };
        let repo = format!("{owner}/{repo}");
        super::markdown::sources(&kept.body)
            .into_iter()
            .filter(|src| {
                !kept.pictures.contains_key(src)
                    && self
                        .refused
                        .get(src)
                        .is_none_or(|again| again.is_some_and(|again| now >= again))
            })
            .filter_map(|src| fetch::ask(&src, &repo).map(|ask| (src, ask)))
            .collect()
    }

    /// Takes a picture read, or why it was not. One that may still come
    /// keeps its place on the page.
    pub(super) fn take_picture(
        &mut self,
        url: &str,
        src: &str,
        read: Result<Saved, fetch::Error>,
        now: Instant,
    ) {
        let saved = match read {
            Ok(saved) => {
                self.refused.remove(src);
                Some(saved)
            }
            Err(error) => {
                tracing::debug!(%error, "Cannot read a description's picture");
                let again = (!error.lasting()).then(|| now + PICTURE_RETRY);
                self.refused.insert(src.to_owned(), again);
                if again.is_some() {
                    return;
                }
                None
            }
        };
        let key = key(url);
        for (_, page) in self.pages.iter().filter(|(at, _)| *at == key) {
            page.found(src, saved.clone());
        }
        if let (Some(kept), Some(saved)) = (self.kept.get_mut(&key), saved) {
            kept.pictures.insert(src.to_owned(), saved);
            self.save();
        }
    }
}

/// Whether the description of `url` is here, so opening it shows it at once.
pub(in crate::chat) fn here(url: &str, cx: &App) -> bool {
    Descriptions::kept(url, cx).is_some()
}
