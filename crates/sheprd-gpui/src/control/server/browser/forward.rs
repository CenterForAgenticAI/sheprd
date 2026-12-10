//! Pages for the person where they are. An agent in a terminal of this
//! computer's core may be watched from a Sheprd on another computer, over
//! SSH; when the person used that window more recently than any window here
//! showing the terminal (`remote_browser::presence`), `browser open` and
//! `browser reload` go there instead, as the labels the remote shim writes,
//! which that window reads over the connection it already holds. The labels
//! are written on a worker, never on the UI thread, and a request no window
//! took is removed after [`UNCLAIMED`].

use super::super::super::protocol::{Caller, ErrorCode, OpenedIn, Placement, Response};
use super::super::{main_windows, socket};
use crate::remote_browser::{self, Action, presence};
use gpui::App;
use sheprd_backend::TerminalId;
use sheprd_core_client::CoreBackend;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

/// How long a forwarded request waits for a window elsewhere to take it.
const UNCLAIMED: Duration = Duration::from_secs(120);
/// Forwarded requests waiting to be removed at once; past this, one stays
/// until a window takes it.
const MAX_WAITING: usize = 16;
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// A terminal of this computer's core whose request goes to windows
/// elsewhere.
pub(super) struct Forward {
    backend: CoreBackend,
    terminal: TerminalId,
}

/// What this app's windows know of `terminal`.
#[derive(Default)]
struct Known {
    /// A window here shows it.
    here: bool,
    /// When the person last used a window here that shows it.
    local: Option<Instant>,
    /// When a window elsewhere was last seen used on it.
    remote: Option<Instant>,
    /// A window elsewhere labelled it at some point.
    elsewhere: bool,
    backend: Option<CoreBackend>,
}

fn known(terminal: &str, cx: &App) -> Known {
    let mut known = Known::default();
    for handle in main_windows(cx) {
        let _ = handle.read_with(cx, |view, _| {
            if view.holds_core_terminal(terminal) {
                known.here = true;
                known.local = known.local.max(view.viewer.last_input());
            }
            known.remote = known.remote.max(view.core_terminals.viewer_seen(terminal));
            let Some(labels) = view.core_terminals.local_labels(terminal) else {
                return;
            };
            known.elsewhere |= labels.keys().any(|name| presence::is_label(name));
            if known.backend.is_none() {
                known.backend = view.core_terminals.local_backend();
            }
        });
    }
    known
}

/// Where `caller`'s `browser open` goes: elsewhere when the person was last
/// there. A request naming a window stays with it.
pub(super) fn open_target(caller: &Caller, cx: &App) -> Option<Forward> {
    let terminal = caller
        .terminal_id
        .as_deref()
        .filter(|_| caller.window.is_none())?;
    let known = known(terminal, cx);
    let route = presence::route(known.here, known.local, known.remote, known.elsewhere);
    if route != presence::Route::Forward {
        return None;
    }
    Some(Forward {
        backend: known.backend?,
        terminal: TerminalId::new(terminal).ok()?,
    })
}

/// Where `caller`'s `browser reload` also goes: to every window elsewhere
/// that ever showed the terminal, since pages may be open in any of them.
pub(super) fn reload_target(caller: &Caller, cx: &App) -> Option<Forward> {
    let terminal = caller.terminal_id.as_deref()?;
    let known = known(terminal, cx);
    if !known.elsewhere {
        return None;
    }
    Some(Forward {
        backend: known.backend?,
        terminal: TerminalId::new(terminal).ok()?,
    })
}

/// Writes `action` on the terminal, then answers `incoming` with `answer`
/// once the core took it, or with the failure.
pub(super) fn send(forward: Forward, action: Action, incoming: socket::Incoming, answer: Response) {
    let id = remote_browser::new_id();
    let Some(labels) = remote_browser::request_labels(&id, &action) else {
        incoming.respond(Response::error(
            ErrorCode::InvalidUrl,
            "The address is too long to send to the window on the other computer",
        ));
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("browser-forward".into())
        .spawn(move || run(forward, labels, incoming, answer));
    if let Err(error) = spawned {
        tracing::warn!(%error, "Could not start a browser forward worker");
    }
}

fn run(
    forward: Forward,
    labels: Vec<(String, String)>,
    incoming: socket::Incoming,
    answer: Response,
) {
    let set: BTreeMap<&str, &str> = labels
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    if let Err(error) = forward
        .backend
        .core()
        .label(forward.terminal.as_str(), &set)
    {
        tracing::warn!(%error, "Could not forward a browser request");
        incoming.respond(Response::error(
            ErrorCode::Failed,
            "Could not reach this computer's herdr-core to ask the window on the other computer",
        ));
        return;
    }
    incoming.respond(answer);
    if WAITING.fetch_add(1, Ordering::AcqRel) >= MAX_WAITING {
        WAITING.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    std::thread::sleep(UNCLAIMED);
    let clear: BTreeMap<&str, &str> = labels.iter().map(|(name, _)| (name.as_str(), "")).collect();
    if let Err(error) = forward
        .backend
        .core()
        .label(forward.terminal.as_str(), &clear)
    {
        tracing::debug!(%error, "Could not remove an unclaimed browser request");
    }
    WAITING.fetch_sub(1, Ordering::AcqRel);
}

/// The answer to a page forwarded to a window elsewhere.
pub(super) fn opened() -> Response {
    Response::Opened {
        opened_in: OpenedIn::Elsewhere,
        workspace_id: None,
        placement: Placement::Tab,
    }
}
