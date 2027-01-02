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
pub(crate) mod tests;

use crate::{chat::chats::ChatPane, control::protocol::events::EventKind, pull_request};
use chrono::NaiveDate;
use gpui::{App, Global, Task};
use look::Look;
use sheprd_chat_protocol::{Command as ChatCommand, CommandId};
use sheprd_github::{
    ServerToken,
    pr_actions::{Action, Actions, Writes},
    pull_request::MergeMethod,
};
use sheprd_traces::day::{self, Change, Entry, Event, Place, Pull, Scroll, Settings, View};
use std::{
    cell::RefCell,
    collections::HashSet,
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
    /// The local day the fields below were last compared on.
    day: Option<NaiveDate>,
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

    /// Forgets what was seen before `today`, so each day's file opens with
    /// all that is in view and reads without the one before it.
    fn turn(&mut self, today: NaiveDate) {
        if self.day == Some(today) {
            return;
        }
        *self = Self {
            pending: std::mem::take(&mut self.pending),
            dropped: self.dropped,
            day: Some(today),
            ..Self::default()
        };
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

    /// Notes the pull requests that changed, `held` being all the store has
    /// at `revision`. Those it let go of are forgotten.
    fn see_pulls(&mut self, revision: u64, held: impl Iterator<Item = Pull>) {
        if self.pulls_seen == Some(revision) {
            return;
        }
        self.pulls_seen = Some(revision);
        let held: Vec<Pull> = held.collect();
        let urls: HashSet<&str> = held.iter().map(|pull| pull.url.as_str()).collect();
        self.pulls.retain(|url| urls.contains(url.as_str()));
        for pull in held {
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

/// Starts `action` on the pull request `actions` follows, for the person,
/// recording it unless it was refused. Only merges and queue changes reserve
/// anything in `writes`, so others may pass an empty one.
pub(crate) fn start_pull_action(
    actions: &mut Actions,
    action: Action,
    allowed: &[MergeMethod],
    token: ServerToken,
    writes: &mut Writes,
) -> sheprd_github::Result<()> {
    let name = look::pull_action(&action);
    actions.start_with(action, allowed, token, writes)?;
    if let Some(target) = actions.target() {
        with(|recorder| {
            recorder.push(Event::PullAction {
                action: name.to_owned(),
                url: target.url.clone(),
            });
        });
    }
    Ok(())
}

/// Sends `command` to `chat` for the person, recording it once it went out.
/// What the app sends unasked goes through [`ChatPane::send`] instead.
pub(crate) fn send_chat(
    chat: &mut ChatPane,
    command: ChatCommand,
) -> crate::chat::Result<CommandId> {
    let event = recording()
        .then(|| look::chat_action(&command))
        .flatten()
        .map(|action| {
            let thread = look::thread(chat);
            Event::Chat {
                action: action.to_owned(),
                pane: chat.target.pane_id.clone(),
                session: thread.as_ref().and_then(|(_, session)| session.clone()),
                chat: thread.map(|(id, _)| id),
            }
        });
    let id = chat.send(command)?;
    if let Some(event) = event {
        with(|recorder| recorder.push(event));
    }
    Ok(id)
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
        let mut samples = 0;
        let mut pruned = None;
        loop {
            let today = chrono::Local::now().date_naive();
            if pruned != Some(today) {
                pruned = Some(today);
                let dir = dir.clone();
                cx.background_executor()
                    .spawn(async move {
                        if let Err(error) = day::prune(&dir, today) {
                            tracing::warn!(%error, "Could not remove old day journals");
                        }
                    })
                    .detach();
            }
            cx.update(|cx| sample(today, cx));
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

fn sample(today: NaiveDate, cx: &mut App) {
    if !recording() {
        return;
    }
    with(|recorder| recorder.turn(today));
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
        with(|recorder| recorder.see_pulls(store.revision(), store.each().map(look::pull)));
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
