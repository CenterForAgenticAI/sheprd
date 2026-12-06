//! The brief `chat new --prompt` hands a chat once its file is written, and,
//! for a chat on another host, once the file is copied there. Both happen
//! off the UI thread; a request that gives up meanwhile leaves no file.

use crate::{
    chat::brief::{self, Brief},
    control::protocol::{ErrorCode, Response},
};
use gpui::App;
use sheprd_client::ConnectTarget;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) type Outcome = Result<Brief, brief::Error>;

/// Where a parked request finds a brief's outcome once it is there. A brief
/// still here when the last owner lets go, because the request was answered,
/// expired, or its caller left, is deleted: only [`Slot::take`] claims one.
#[derive(Clone, Default)]
pub(super) struct Slot(Rc<Unclaimed>);

#[derive(Default)]
struct Unclaimed(RefCell<Option<Outcome>>);

impl Drop for Unclaimed {
    fn drop(&mut self) {
        if let Some(Ok(brief)) = self.0.get_mut().take() {
            // Removing a host's copy blocks on its connection.
            let spawned = std::thread::Builder::new()
                .name("sheprd-brief-discard".into())
                .spawn(move || brief.discard());
            if let Err(error) = spawned {
                tracing::warn!(%error, "A brief no chat read stays in the temporary folder");
            }
        }
    }
}

impl Slot {
    pub(super) fn take(&self) -> Option<Outcome> {
        self.0.0.borrow_mut().take()
    }

    /// Runs `work` off the UI thread and puts its outcome here, where its
    /// request claims it or, once none waits for it anymore, it is deleted.
    pub(super) fn fill(&self, work: impl Future<Output = Outcome> + Send + 'static, cx: &App) {
        let task = cx.background_executor().spawn(work);
        let slot = self.clone();
        cx.spawn(async move |_| {
            let outcome = task.await;
            *slot.0.0.borrow_mut() = Some(outcome);
        })
        .detach();
    }
}

/// Set once the request that asked for a copy is answered or dropped, which
/// stops the copy between its steps.
#[derive(Default)]
pub(super) struct Abandon(Arc<AtomicBool>);

impl Abandon {
    pub(super) fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}

impl Drop for Abandon {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Copies `brief` to `target`, where its chat runs. A brief that does not
/// get there is deleted.
pub(super) fn copy(
    brief: Brief,
    target: ConnectTarget,
    cancelled: Arc<AtomicBool>,
    cx: &App,
) -> Slot {
    let slot = Slot::default();
    slot.fill(
        async move {
            let copied = brief::stage(&brief, &target, &cancelled);
            if copied.is_err() {
                brief.discard();
            }
            copied
        },
        cx,
    );
    slot
}

/// How a brief that never reached a chat is reported to the caller: one the
/// chat's program or host cannot take, including a copy that could not be
/// made there, is unsupported (exit 8); a file this machine could not write
/// failed.
pub(super) fn refusal(error: &brief::Error) -> Response {
    let code = match error {
        brief::Error::Unsupported
        | brief::Error::HostUnsupported
        | brief::Error::Probe(_)
        | brief::Error::Copy(_)
        | brief::Error::CopyPath
        | brief::Error::NotRemote => ErrorCode::Unsupported,
        brief::Error::Create(_) | brief::Error::Keep(_) | brief::Error::Write(_) => {
            ErrorCode::Failed
        }
    };
    Response::error(code, error.to_string())
}
