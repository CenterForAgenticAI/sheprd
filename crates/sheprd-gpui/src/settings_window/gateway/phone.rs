//! A sign-in a phone asked for, until the phone hears how it went.
use super::Task;
use sheprd_mcp::gateway::{Config, review::Review, review::Stage};
use std::sync::Arc;
use uuid::Uuid;

type Report = Arc<dyn Fn(Stage) + Send + Sync>;

/// Reports a failure when dropped unfinished, so a question nobody answers
/// does not leave the phone waiting.
pub(in crate::settings_window) struct PhoneSignIn {
    record: Uuid,
    send: Option<Report>,
}

impl PhoneSignIn {
    pub(super) fn new(record: Uuid, review: Review) -> Self {
        Self::with(record, move |stage| {
            if let Ok(config) = Config::local() {
                review.report(&config, stage);
            }
        })
    }

    pub(in crate::settings_window) fn with(
        record: Uuid,
        send: impl Fn(Stage) + Send + Sync + 'static,
    ) -> Self {
        Self {
            record,
            send: Some(Arc::new(send)),
        }
    }

    /// Says that the browser is open. Blocks, like [`Self::finish`].
    pub(super) fn browser(&self) -> impl FnOnce() + Send + 'static {
        let send = self.send.clone();
        move || {
            if let Some(send) = send {
                send(Stage::Browser);
            }
        }
    }

    pub(super) fn finish(mut self, stage: Stage) {
        if let Some(send) = self.send.take() {
            send(stage);
        }
    }

    /// Whether `task` is a step of this sign-in.
    pub(in crate::settings_window) fn goes_on(&self, task: &Task) -> bool {
        matches!(task, Task::Login(r) | Task::Address(r) | Task::Confirm(r, _) if r.id == self.record)
    }
}

impl Drop for PhoneSignIn {
    fn drop(&mut self) {
        if let Some(send) = self.send.take() {
            // It talks to the gateway, which must not hold up the window.
            let _ = std::thread::Builder::new()
                .name("mcp-phone-report".into())
                .spawn(move || send(Stage::Failed));
        }
    }
}
