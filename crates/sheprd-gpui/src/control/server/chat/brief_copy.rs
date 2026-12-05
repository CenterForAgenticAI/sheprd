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

/// Where a parked request finds a brief's outcome once it is there.
#[derive(Clone, Default)]
pub(super) struct Slot(Rc<RefCell<Option<Outcome>>>);

impl Slot {
    pub(super) fn take(&self) -> Option<Outcome> {
        self.0.borrow_mut().take()
    }

    /// Runs `work` off the UI thread and puts its outcome here, or, once no
    /// request waits for it anymore, deletes the brief it made.
    pub(super) fn fill(&self, work: impl Future<Output = Outcome> + Send + 'static, cx: &App) {
        let task = cx.background_executor().spawn(work);
        let slot = self.clone();
        cx.spawn(async move |cx| {
            let outcome = task.await;
            if Rc::strong_count(&slot.0) > 1 {
                *slot.0.borrow_mut() = Some(outcome);
            } else if let Ok(brief) = outcome {
                cx.background_executor()
                    .spawn(async move { brief.discard() })
                    .detach();
            }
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

/// How a brief that never reached a chat is reported to the caller.
pub(super) fn refusal(error: &brief::Error) -> Response {
    let code = match error {
        brief::Error::Unsupported | brief::Error::HostUnsupported => ErrorCode::Unsupported,
        _ => ErrorCode::Failed,
    };
    Response::error(code, error.to_string())
}
