//! One thread per shown terminal. It owns the attached `Terminal`, whatever
//! backend made it, applies the view's commands between waits for output,
//! and keeps the latest screen in a mailbox the window reads on its tick.
//! Nothing here runs on the UI thread, and the UI never waits for it.

use super::screen::Pending;
#[cfg(test)]
use super::screen::Screen;
use crate::wake::WakeSender;
use sheprd_backend::{
    Backend, ClientPaneInputEvent, History, HistoryAnswer, Role, Size, SurfaceUpdate, Terminal,
    TerminalId,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How long a wait for output lasts before queued commands are applied when
/// the backend has no waker.
const POLL: Duration = Duration::from_millis(8);
/// The same when the backend has a waker: output and every queued command end
/// the wait at once, so an idle terminal only checks now and then that no
/// wake was missed.
const IDLE_POLL: Duration = Duration::from_secs(1);
/// An observer's wait. Backends read the size its active viewer set between
/// waits, at most every 500 ms, and nothing wakes them for it.
const OBSERVER_POLL: Duration = Duration::from_millis(250);
/// Commands queued for one terminal; typing faster than this drops keys
/// with a warning rather than growing without bound.
const MAX_COMMANDS: usize = 256;
/// How long an ended terminal's worker waits for a request before checking
/// whether its view is gone.
const ENDED_WAIT: Duration = Duration::from_millis(250);
/// History answers the view has not taken. A view keeps a request or two
/// outstanding, so more than this means it stopped reading; the oldest go.
const MAX_ANSWERS: usize = 8;

/// A history request's answer, or why the terminal could not give one. The
/// backend's error type is erased here, where answers cross to the UI.
pub(crate) type Answer = Result<HistoryAnswer, Arc<dyn std::error::Error + Send + Sync>>;

/// What the view asks of its terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// The view's cell size in whole pixels.
    CellPixels(u16, u16),
    Focus(bool),
    /// A question about, or change to, the view's history, answered under
    /// `id` in the mailbox.
    History {
        id: u64,
        request: History,
    },
    Input(ClientPaneInputEvent),
    Resize(Size),
}

/// Pending screen updates, and whether the window has seen them.
#[derive(Default)]
pub(crate) struct Mailbox {
    answers: Mutex<VecDeque<(u64, Answer)>>,
    changed: AtomicBool,
    notify: Mutex<Option<WakeSender>>,
    pending: Mutex<Pending>,
    stop: AtomicBool,
}

impl Mailbox {
    /// Registers a foreground wakeup sender fired whenever new screen updates
    /// or history answers land in the mailbox.
    pub(crate) fn set_notifier(&self, sender: WakeSender) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        if self.changed.load(Ordering::Acquire) {
            self.wake_ui();
        }
    }

    fn wake_ui(&self) {
        if let Some(sender) = self
            .notify
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            sender.wake();
        }
    }

    pub(super) fn update(&self, change: impl FnOnce(&mut Pending)) {
        change(&mut self.pending.lock().unwrap_or_else(PoisonError::into_inner));
        self.changed.store(true, Ordering::Release);
        self.wake_ui();
    }

    pub(super) fn answer(&self, id: u64, answer: Answer) {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if answers.len() == MAX_ANSWERS {
            answers.pop_front();
        }
        answers.push_back((id, answer));
        drop(answers);
        self.changed.store(true, Ordering::Release);
        self.wake_ui();
    }

    /// Pending screen deltas since the last take, together with the history
    /// answers that arrived since, oldest first. The answers are drained while
    /// the pending lock is held: the worker records each screen before it
    /// answers anything after it, so none was made from a newer screen than
    /// the deltas taken with it.
    pub(crate) fn take_with_answers(&self) -> (Option<Pending>, Vec<(u64, Answer)>) {
        if !self.changed.swap(false, Ordering::AcqRel) {
            return (None, Vec::new());
        }
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let answers = self
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        (Some(std::mem::take(&mut *pending)), answers)
    }

    /// The history answers that arrived since the last take, oldest first.
    #[cfg(test)]
    pub(crate) fn take_answers(&self) -> Vec<(u64, Answer)> {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn changed(&self) -> bool {
        self.changed.load(Ordering::Acquire)
    }

    /// Applies any pending deltas onto `screen` and returns whether anything
    /// changed.
    #[cfg(test)]
    pub(crate) fn take_into(&self, screen: &mut Screen) -> bool {
        let Some(pending) = self.take_with_answers().0 else {
            return false;
        };
        let (bells, clipboard) = screen.apply_pending(pending);
        screen.bells = bells;
        screen.clipboard = clipboard;
        true
    }

    /// The screen built from pending deltas, when anything changed since the
    /// last take.
    #[cfg(test)]
    pub(crate) fn take(&self) -> Option<Screen> {
        let mut screen = Screen::default();
        self.take_into(&mut screen).then_some(screen)
    }
}

type TerminalWaker = Arc<dyn Fn() + Send + Sync>;

/// Both dimensions must be known before the first bytes reach the emulator.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub(super) size: Size,
    pub(super) cell: (u16, u16),
}

/// The view's end of a terminal's worker. Dropping it stops the worker
/// immediately when the backend has a waker, else on its next wait; nothing
/// joins it.
pub(crate) struct Link {
    pub(super) initial: Grid,
    commands: std::sync::mpsc::SyncSender<Command>,
    pub(crate) mailbox: Arc<Mailbox>,
    waker: Arc<OnceLock<TerminalWaker>>,
}

impl Link {
    fn wake(&self) {
        if let Some(wake) = self.waker.get() {
            wake();
        }
    }

    pub(super) fn queue_input(&self, input: ClientPaneInputEvent) -> bool {
        let sent = self.commands.try_send(Command::Input(input)).is_ok();
        if sent {
            self.wake();
        }
        sent
    }

    pub(crate) fn send(&self, command: Command) {
        match self.commands.try_send(command) {
            Ok(()) => self.wake(),
            Err(error) => tracing::warn!(?error, "Dropped input for a herdr-core terminal"),
        }
    }
}

impl Link {
    pub(super) fn cancel(&self) {
        self.mailbox.stop.store(true, Ordering::Release);
        self.wake();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
pub(crate) fn spawn<B: Backend + 'static>(
    backend: B,
    id: TerminalId,
    size: Size,
    role: Role,
) -> std::io::Result<Link> {
    spawn_on_grid(
        backend,
        id,
        Grid {
            size,
            cell: (8, 16),
        },
        role,
    )
}

/// Attaches `id` on a new thread and keeps its screen in the returned link.
pub(super) fn spawn_on_grid<B>(
    backend: B,
    id: TerminalId,
    initial: Grid,
    role: Role,
) -> std::io::Result<Link>
where
    B: Backend + 'static,
{
    let (commands, queue) = std::sync::mpsc::sync_channel(MAX_COMMANDS);
    let mailbox = Arc::new(Mailbox::default());
    let shared = Arc::clone(&mailbox);
    let waker = Arc::new(OnceLock::new());
    let worker_waker = Arc::clone(&waker);
    std::thread::Builder::new()
        .name("herdr-core-terminal".into())
        .spawn(move || run(&backend, &id, initial, role, &queue, &shared, &worker_waker))?;
    Ok(Link {
        initial,
        commands,
        mailbox,
        waker,
    })
}

fn run<B: Backend>(
    backend: &B,
    id: &TerminalId,
    initial: Grid,
    role: Role,
    queue: &std::sync::mpsc::Receiver<Command>,
    mailbox: &Mailbox,
    waker: &OnceLock<TerminalWaker>,
) {
    let fail = |error: &dyn std::error::Error| {
        tracing::info!(%error, terminal = %id, "herdr-core terminal stopped");
        mailbox.update(|pending| pending.failure = Some(error.to_string()));
    };
    let mut terminal = match backend.attach_cancellable(id, initial.size, role, &|| {
        mailbox.stop.load(Ordering::Acquire)
    }) {
        Ok(terminal) => terminal,
        Err(error) => return fail(&error),
    };
    if mailbox.stop.load(Ordering::Acquire) {
        return;
    }
    // Kitty fixes image spans and the following cursor position as bytes
    // arrive. Even the first next() can replay them before layout runs.
    let (width, height) = initial.cell;
    if let Err(error) = terminal.cell_pixels(width, height) {
        return fail(&error);
    }
    let has_waker = if let Some(wake) = terminal.waker() {
        let _ = waker.set(wake);
        true
    } else {
        false
    };
    let poll_wait = match (has_waker, role) {
        (false, _) => POLL,
        (true, Role::Active) => IDLE_POLL,
        (true, Role::Observer) => OBSERVER_POLL,
    };
    // Every scene passes through here in order, so image bytes sent once
    // are kept even when the window takes only the latest screen.
    let mut images = sheprd_client::ImageStore::default();
    while !mailbox.stop.load(Ordering::Acquire) {
        let mut wait = poll_wait;
        // Keep commands in the bounded channel until the new emulator
        // has loaded its modes and history. A dropped link discards them.
        if !terminal.replay_pending() {
            for command in queue.try_iter() {
                if mailbox.stop.load(Ordering::Acquire) {
                    return;
                }
                // A resize rewraps the text: its screen is shown before any
                // later request is answered, as an output's is, so an answer
                // never names rows of a text the view has not seen.
                let resized = matches!(command, Command::Resize(_));
                let applied = match command {
                    Command::CellPixels(width, height) => terminal.cell_pixels(width, height),
                    Command::Focus(focused) => terminal.focus(focused),
                    Command::History { id, request } => {
                        answer(&mut terminal, id, &request, mailbox);
                        Ok(())
                    }
                    Command::Input(input) => terminal.input(&input),
                    Command::Resize(size) => terminal.resize(size),
                };
                if let Err(error) = applied {
                    return fail(&error);
                }
                // What it changed here (a scroll, a clear) is shown now: its wake
                // is spent, and the program may have nothing to say about it.
                wait = Duration::ZERO;
                if resized {
                    break;
                }
            }
        }
        match terminal.next(wait) {
            Ok(updates) if updates.is_empty() => {}
            Ok(mut updates) => {
                let ended = updates
                    .iter()
                    .any(|update| matches!(update, SurfaceUpdate::Ended(_)));
                let mut pictures = false;
                for update in &mut updates {
                    if let SurfaceUpdate::Graphics(scene) = update {
                        images.receive_shown_scene(scene);
                        pictures = true;
                    }
                }
                let published = pictures.then(|| images.published());
                mailbox.update(|pending| {
                    updates.into_iter().for_each(|update| pending.apply(update));
                    if let Some(published) = published {
                        pending.images = Some(super::screen::Images(published));
                    }
                });
                // An ended terminal's last screen stays shown; its stream
                // answers at once from here on, so waiting again would spin.
                if ended {
                    return after_end(&mut terminal, queue, mailbox);
                }
            }
            Err(error) => return fail(&error),
        }
    }
}

/// Answers `request` into the mailbox. A failed answer is the view's to
/// show; the terminal goes on.
fn answer<T: Terminal>(terminal: &mut T, id: u64, request: &History, mailbox: &Mailbox) {
    let answer = terminal
        .history(request)
        .map_err(|error| Arc::new(error) as Arc<_>);
    mailbox.answer(id, answer);
}

/// After its program ended, a terminal's history still answers: the worker
/// waits for the view's history requests and wheel turns, and shows what
/// they change, until the view goes. Nothing reaches the ended program.
fn after_end<T: Terminal>(
    terminal: &mut T,
    queue: &std::sync::mpsc::Receiver<Command>,
    mailbox: &Mailbox,
) {
    use std::sync::mpsc::RecvTimeoutError;
    while !mailbox.stop.load(Ordering::Acquire) {
        let command = match queue.recv_timeout(ENDED_WAIT) {
            Ok(command) => command,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match command {
            Command::History { id, request } => answer(terminal, id, &request, mailbox),
            // A wheel turn scrolls the history; anything the program would
            // have read has nowhere to go.
            Command::Input(input) => {
                if let Err(error) = terminal.input(&input) {
                    tracing::debug!(%error, "Input to an ended herdr-core terminal dropped");
                }
            }
            Command::CellPixels(..) | Command::Focus(_) | Command::Resize(_) => continue,
        }
        match terminal.next(Duration::ZERO) {
            Ok(updates) if updates.is_empty() => {}
            Ok(updates) => mailbox
                .update(|pending| updates.into_iter().for_each(|update| pending.apply(update))),
            Err(error) => tracing::debug!(%error, "An ended herdr-core terminal did not redraw"),
        }
    }
}
