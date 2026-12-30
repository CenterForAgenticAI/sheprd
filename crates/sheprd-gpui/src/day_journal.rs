//! Records the person's day for a later replay, when `[day_journal] enabled`
//! is set: where each window is, its layout, commands, what was sent to
//! chats, and pull requests as they change. `sheprd_traces::day` says what a
//! file holds and keeps, and what is never written.
//!
//! What the windows show is compared four times a second rather than
//! reported by each feature, so nothing that changes a view has to know of
//! this. Entries collect on the UI thread and are written off it every two
//! seconds. While the setting is off, every call here is one check.

mod look;
#[cfg(test)]
mod tests;

use crate::{control::protocol::events::EventKind, pull_request};
use gpui::{App, Global, Task};
use look::Look;
use sheprd_chat_protocol::Command as ChatCommand;
use sheprd_traces::day::{self, Change, Entry, Event, Place, Pull, Scroll, Settings, View};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const SAMPLE: Duration = Duration::from_millis(250);
/// Samples between writes.
const WRITE_EVERY: u32 = 8;
/// The most entries waiting for a write; later ones are dropped.
const MAX_PENDING: usize = 20_000;

#[derive(Default)]
struct Recorder {
    pending: Vec<Entry>,
    dropped: usize,
    /// The front window, once looked at.
    active: Option<Option<u64>>,
    places: Change<u64, Place>,
    views: Change<u64, View>,
    scrolls: Change<u64, Scroll>,
    pulls: Change<String, Pull>,
    /// The pull request store's revision last compared.
    pulls_seen: Option<u64>,
}

impl Recorder {
    fn push(&mut self, event: Event) {
        if self.pending.len() >= MAX_PENDING {
            self.dropped += 1;
            return;
        }
        self.pending.push(Entry {
            at: chrono::Utc::now().timestamp_millis(),
            event,
        });
    }

    /// Notes what changed since the last look at the windows.
    fn see(&mut self, active: Option<u64>, looks: Vec<Look>) {
        if self.active != Some(active) {
            self.active = Some(active);
            self.push(Event::Active { window: active });
        }
        let open = |window: &u64| looks.iter().any(|look| look.window == *window);
        self.places.retain(open);
        self.views.retain(open);
        self.scrolls.retain(open);
        for look in looks {
            let window = look.window;
            if self.views.see(window, look.view.clone()) {
                self.push(Event::View {
                    window,
                    view: look.view,
                });
            }
            // Nothing settled is in view while a host's focus moves.
            if let Some(place) = look.place
                && self.places.see(window, place.clone())
            {
                self.push(Event::Place { window, place });
            }
            if let Some(scroll) = look.scroll
                && self.scrolls.see(window, scroll.clone())
            {
                self.push(Event::Scroll { window, scroll });
            }
        }
    }

    fn see_pulls(&mut self, store: &pull_request::Store) {
        if self.pulls_seen == Some(store.revision()) {
            return;
        }
        self.pulls_seen = Some(store.revision());
        for pr in store.each() {
            let pull = look::pull(pr);
            if self.pulls.see(pull.url.clone(), pull.clone()) {
                self.push(Event::Pull(pull));
            }
        }
    }
}

thread_local! {
    /// `None` while the setting is off. Only the UI thread's is ever set.
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

fn with(update: impl FnOnce(&mut Recorder)) {
    RECORDER.with(|recorder| {
        if let Some(recorder) = recorder.borrow_mut().as_mut() {
            update(recorder);
        }
    });
}

fn recording() -> bool {
    RECORDER.with(|recorder| recorder.borrow().is_some())
}

/// A command ran in `window`.
pub(crate) fn command(command: sheprd_commands::Command, window: gpui::WindowId) {
    with(|recorder| {
        recorder.push(Event::Command {
            window: window.as_u64(),
            name: format!("{command:?}"),
        });
    });
}

/// `sheprd events` logged something. File locks are agents' work, and name
/// files, so they are left out.
pub(crate) fn app_event(kind: EventKind, subject: &str, detail: Option<&str>) {
    if kind == EventKind::Lock {
        return;
    }
    with(|recorder| {
        recorder.push(Event::App {
            name: kind.name().to_owned(),
            subject: subject.to_owned(),
            detail: detail.map(str::to_owned),
        });
    });
}

/// The person asked GitHub for `action` on the pull request at `url`.
pub(crate) fn pull_action(action: &sheprd_github::pr_actions::Action, url: &str) {
    with(|recorder| {
        recorder.push(Event::PullAction {
            action: look::pull_action(action).to_owned(),
            url: url.to_owned(),
        });
    });
}

/// What sending a command to a chat is recorded as, held until it was sent.
#[must_use]
pub(crate) struct Sending(Option<Event>);

impl Sending {
    /// Records it if `sent` says it went out.
    pub(crate) fn sent<T, E>(self, sent: &Result<T, E>) {
        if sent.is_ok()
            && let Some(event) = self.0
        {
            with(|recorder| recorder.push(event));
        }
    }
}

/// The person is about to send `command` to `chat`.
pub(crate) fn chat(chat: &crate::chat::chats::ChatPane, command: &ChatCommand) -> Sending {
    Sending(
        recording()
            .then(|| look::chat_action(command))
            .flatten()
            .map(|action| {
                let thread = look::thread(chat);
                Event::Chat {
                    action: action.to_owned(),
                    pane: chat.target.pane_id.clone(),
                    session: thread.as_ref().and_then(|(_, session)| session.clone()),
                    chat: thread.map(|(id, _)| id),
                }
            }),
    )
}

/// Keeps the sampling loop going; dropping it stops the loop.
struct Service {
    _task: Task<()>,
}

impl Global for Service {}

/// Follows the setting, unless there is no state directory to write to.
pub(crate) fn install(cx: &mut App) {
    if day::dir().is_none() {
        return;
    }
    cx.on_app_quit(|cx| {
        let entries = stop();
        cx.background_executor().spawn(async move {
            if let Some(dir) = day::dir() {
                write(&dir, &entries, 0);
            }
        })
    })
    .detach();
    let initial = cx.global::<crate::app::InitialAppearance>();
    // An unreadable settings file must not start recording.
    if initial.error.is_none() {
        let settings = initial.config.day_journal;
        configure(cx, settings);
    }
    crate::config::watch::follow(cx, "day journal", |config| config.day_journal, configure)
        .detach();
}

fn configure(cx: &mut App, settings: Settings) {
    let Some(dir) = day::dir().filter(|_| settings.enabled != recording()) else {
        return;
    };
    if settings.enabled {
        start();
        let task = follow(dir, cx);
        cx.set_global(Service { _task: task });
    } else {
        if cx.has_global::<Service>() {
            cx.remove_global::<Service>();
        }
        let entries = stop();
        cx.background_executor()
            .spawn(async move { write(&dir, &entries, 0) })
            .detach();
    }
    tracing::info!(enabled = settings.enabled, "Day journal");
}

fn start() {
    let mut recorder = Recorder::default();
    recorder.push(Event::Started {
        version: crate::APP_VERSION.to_owned(),
    });
    RECORDER.with(|slot| *slot.borrow_mut() = Some(recorder));
}

/// Stops recording, giving what is left to write.
fn stop() -> Vec<Entry> {
    with(|recorder| recorder.push(Event::Stopped));
    RECORDER
        .with(|slot| slot.borrow_mut().take())
        .map_or_else(Vec::new, |recorder| recorder.pending)
}

fn follow(dir: PathBuf, cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        let pruned = dir.clone();
        cx.background_executor()
            .spawn(async move {
                let today = chrono::Local::now().date_naive();
                if let Err(error) = day::prune(&pruned, today) {
                    tracing::warn!(%error, "Could not remove old day journals");
                }
            })
            .await;
        let mut samples = 0;
        loop {
            cx.update(sample);
            samples += 1;
            if samples == WRITE_EVERY {
                samples = 0;
                let (mut entries, mut dropped) = (Vec::new(), 0);
                with(|recorder| {
                    entries = std::mem::take(&mut recorder.pending);
                    dropped = std::mem::take(&mut recorder.dropped);
                });
                if !entries.is_empty() {
                    let dir = dir.clone();
                    // Detached: a stop drops this loop, not what it took.
                    cx.background_executor()
                        .spawn(async move { write(&dir, &entries, dropped) })
                        .detach();
                }
            }
            cx.background_executor().timer(SAMPLE).await;
        }
    })
}

fn sample(cx: &mut App) {
    if !recording() {
        return;
    }
    let active = cx.active_window().map(|window| window.window_id());
    let mut front = None;
    let mut looks = Vec::new();
    for handle in crate::control::main_windows(cx) {
        let id = handle.window_id();
        if let Ok(look) = handle.update(cx, |view, window, cx| view.day_look(window, cx)) {
            looks.push(look);
        }
        if active == Some(id) {
            front = Some(id.as_u64());
        }
    }
    with(|recorder| recorder.see(front, looks));
    if let Some(shared) = cx.try_global::<pull_request::Shared>()
        && let Ok(store) = shared.0.try_borrow()
    {
        with(|recorder| recorder.see_pulls(&store));
    }
}

/// Held across a write, so two never interleave in one file.
static FILE: Mutex<()> = Mutex::new(());
/// Whether the last write lost entries, so a full or read-only disk is
/// logged once rather than every two seconds.
static LOSING: AtomicBool = AtomicBool::new(false);

fn write(dir: &Path, entries: &[Entry], dropped: usize) {
    if entries.is_empty() {
        return;
    }
    let _file = FILE.lock().unwrap_or_else(PoisonError::into_inner);
    let result = day::append(dir, entries);
    let lost = !matches!(result, Ok(0)) || dropped > 0;
    if LOSING.swap(lost, Ordering::Relaxed) || !lost {
        return;
    }
    match result {
        Ok(full) => tracing::warn!(full, dropped, "The day journal dropped entries"),
        Err(error) => tracing::warn!(%error, "Could not write the day journal"),
    }
}
