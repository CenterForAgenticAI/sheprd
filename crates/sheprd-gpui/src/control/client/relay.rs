//! Commands typed on a host whose terminals a Sheprd on another computer
//! shows. That app's control socket is out of reach from here, but it is
//! connected to this host's herdr-core, so the request goes there as labels
//! on the caller's own terminal ([`remote`]), as the managed shim sends it.
//! The window driving the terminal claims it, acts, and leaves its answer.
use super::{env_id, local::processes::core_endpoint};
use crate::control::protocol::{
    ErrorCode, Request, Response,
    chat::ChatOp,
    signing::SigningOp,
    work::{
        WorkOp,
        remote::{self, CLAIM_PREFIX, MAX_REPLY, MAX_REQUEST, REPLY_PREFIX, REQUEST_PREFIX},
    },
};
use sheprd_backend::{TerminalBackend, TerminalId};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How long a window may take to claim a request. None doing so by then
/// means none shows this terminal, and the request is taken back.
const CLAIM_WAIT: Duration = Duration::from_secs(15);
/// The least a claimed request may take to be answered, and what the app's
/// own time to answer gets on top for the way there and back.
const ANSWER_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(200);

/// `answer`, or, when no app here serves the caller, the answer of the one
/// on another computer that shows its terminal. Nothing was done here in
/// either case, so asking there never does the work twice.
pub(super) fn or_else(
    request: &Request,
    answer: Result<Response, crate::control::Error>,
) -> crate::Result<Response> {
    if !unserved(&answer) {
        return Ok(answer?);
    }
    let (Some(asked), Some(terminal)) = (relayed(request), callers_terminal()) else {
        return Ok(answer?);
    };
    let core = match core_endpoint().and_then(|endpoint| {
        sheprd_core_client::Core::connect(&endpoint)
            .map_err(|source| crate::processes::Error::Core(source).into())
    }) {
        Ok(core) => core,
        Err(error) => {
            tracing::debug!(%error, "No herdr-core to relay through");
            return Ok(answer?);
        }
    };
    let labels = OnCore {
        core: &core,
        terminal: terminal.as_str(),
    };
    let id = sheprd_chat_protocol::EndpointId::random().to_string();
    match exchange(&labels, &asked, &id, CLAIM_WAIT, POLL)? {
        Some(response) => Ok(response),
        None => Ok(answer?),
    }
}

/// Whether no app here took the request: none runs, or the one that does
/// shows no such terminal.
fn unserved(answer: &Result<Response, crate::control::Error>) -> bool {
    matches!(
        answer,
        Err(crate::control::Error::Unavailable { .. })
            | Ok(Response::Error {
                code: ErrorCode::WorkspaceNotFound | ErrorCode::NoWindow,
                ..
            })
    )
}

/// The request as another computer's app takes it, if it does at all.
fn relayed(request: &Request) -> Option<remote::Request> {
    let (window, operation) = match request {
        Request::Work(call) => (call.caller.window, call.op.clone()),
        Request::Chat(call) if matches!(call.op, ChatOp::New { .. } | ChatOp::NewSpace { .. }) => (
            call.caller.window,
            WorkOp::Chat {
                chat: Box::new(call.op.clone()),
            },
        ),
        // The person makes the key there: see [`WorkOp::SigningOpen`].
        Request::Signing(call) if matches!(call.op, SigningOp::Create | SigningOp::Open) => {
            (call.caller.window, WorkOp::SigningOpen {})
        }
        _ => return None,
    };
    Some(remote::Request {
        version: remote::VERSION,
        window,
        operation,
    })
}

/// The herdr-core terminal this runs in; one on a machine the core added
/// (`box/t7`), or of another backend, is not driven through this core.
fn callers_terminal() -> Option<TerminalId> {
    TerminalId::new(env_id("HC_TERMINAL_ID")?)
        .ok()
        .filter(|terminal| {
            TerminalBackend::owner(terminal) == TerminalBackend::Core
                && !terminal.as_str().contains('/')
        })
}

/// The labels of one terminal, apart from the core so tests need none.
trait Labels {
    /// Sets each label, or removes it when empty; the labels after that.
    fn set(&self, labels: &BTreeMap<&str, &str>) -> crate::Result<BTreeMap<String, String>>;
    /// The labels now; `None` once the terminal is gone.
    fn read(&self) -> crate::Result<Option<BTreeMap<String, String>>>;
}

struct OnCore<'a> {
    core: &'a sheprd_core_client::Core,
    terminal: &'a str,
}

impl Labels for OnCore<'_> {
    fn set(&self, labels: &BTreeMap<&str, &str>) -> crate::Result<BTreeMap<String, String>> {
        self.core
            .label(self.terminal, labels)
            .map(|terminal| terminal.labels)
            .map_err(|source| crate::processes::Error::Core(source).into())
    }

    fn read(&self) -> crate::Result<Option<BTreeMap<String, String>>> {
        let list = self
            .core
            .list(false)
            .map_err(crate::processes::Error::Core)?;
        Ok(list
            .terminals
            .into_iter()
            .find(|terminal| terminal.address == self.terminal)
            .map(|terminal| terminal.labels))
    }
}

fn refused(code: ErrorCode, message: impl Into<String>) -> crate::Error {
    crate::control::Error::Rejected {
        code,
        message: message.into(),
    }
    .into()
}

/// Sends `asked` once and waits for its answer. `None` when no window took
/// it: it was taken back before any could act on it. Never sent again, as a
/// claimed request may have been acted on even if no answer comes.
fn exchange(
    labels: &impl Labels,
    asked: &remote::Request,
    id: &str,
    claim_wait: Duration,
    poll: Duration,
) -> crate::Result<Option<Response>> {
    let text = serde_json::to_string(asked)?;
    if text.len() > MAX_REQUEST {
        return Err(refused(
            ErrorCode::InvalidRequest,
            format!("A request from an SSH host is at most {MAX_REQUEST} bytes"),
        ));
    }
    let (key, reply, claim) = (
        format!("{REQUEST_PREFIX}{id}"),
        format!("{REPLY_PREFIX}{id}"),
        format!("{CLAIM_PREFIX}{id}"),
    );
    labels.set(&BTreeMap::from([(key.as_str(), text.as_str())]))?;
    let answer = wait(labels, asked, (&key, &reply, &claim), claim_wait, poll);
    let cleared = labels.set(&BTreeMap::from([
        (key.as_str(), ""),
        (reply.as_str(), ""),
        (claim.as_str(), ""),
    ]));
    if let Err(error) = cleared {
        tracing::debug!(%error, "Relayed request's labels were not removed");
    }
    answer
}

fn wait(
    labels: &impl Labels,
    asked: &remote::Request,
    (key, reply, claim): (&str, &str, &str),
    claim_wait: Duration,
    poll: Duration,
) -> crate::Result<Option<Response>> {
    let sent = Instant::now();
    let answer_wait = ANSWER_WAIT + Duration::from_secs(asked.operation.wait_seconds());
    loop {
        let found = labels.read()?.unwrap_or_default();
        if let Some(text) = found.get(reply) {
            if text.len() > MAX_REPLY {
                return Err(refused(ErrorCode::Failed, "Sheprd's answer is too large"));
            }
            return Ok(Some(serde_json::from_str(text)?));
        }
        if !found.contains_key(key) {
            return Err(refused(
                ErrorCode::Failed,
                "Sheprd dropped the request; check the app before trying again",
            ));
        }
        let waited = sent.elapsed();
        if found.contains_key(claim) {
            if waited >= answer_wait {
                return Err(refused(
                    ErrorCode::Timeout,
                    "Sheprd took the request but did not answer in time; check the app before trying again",
                ));
            }
        } else if waited >= claim_wait {
            // Writes apply in order: a window that has not claimed it by now
            // finds it gone, and one that just did shows here.
            let left = labels.set(&BTreeMap::from([(key, "")]))?;
            if left.contains_key(claim) {
                return Err(refused(
                    ErrorCode::Timeout,
                    "Sheprd took the request as it was withdrawn; check the app before trying again",
                ));
            }
            return Ok(None);
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
