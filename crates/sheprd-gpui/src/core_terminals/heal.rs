//! A core whose executable was replaced while it ran, as a rebuild or an
//! in-place update does, refuses every new terminal until it restarts
//! (`sheprd_core_client::Error::stale_core`). This computer's core is
//! restarted once and the start tried again on the new one; programs already
//! running keep running. Another host's is left to its user, with what to
//! run there.

use super::{Error, Host, provider::Provider};
use crate::{i18n::fl, notifications::Notice, window::Flash};
use gpui::Context;
use sheprd_backend::{Spawn, TerminalInfo};
use sheprd_core_client::CoreBackend;
use std::time::Instant;

/// Spawns `spawn` on `provider`, restarting this computer's stale core once
/// (or joining the core another start just restarted). Returns the link to
/// the new core when it replaced `provider`'s: the window takes it in place
/// of its own link to the old one. Blocking.
pub(super) fn spawn(
    provider: &mut Provider,
    host: &Host,
    spawn: &Spawn,
) -> (Result<TerminalInfo, Error>, Option<CoreBackend>) {
    // The App Store build only joins a core: one it started would inherit
    // its sandbox.
    let repairs = *host == Host::Local && !cfg!(feature = "mas");
    let seen = super::hub::restarts();
    let (started, replaced) = retry(
        provider,
        repairs,
        |provider| provider.spawn(spawn),
        |stale| super::hub::repair(seen, stale).map(Provider::Core),
    );
    let core = match provider {
        Provider::Core(core) if replaced => Some(core.clone()),
        _ => None,
    };
    (started, core)
}

/// What [`spawn`] decides, over any provider: `start` once, and when the
/// core is stale or the link to it was lost and `repairs`, ask `repair` for
/// a provider on a fresh link (`true` when the core is stale and must be
/// restarted) and `start` again there. True when `provider` was replaced.
pub(super) fn retry<P, T>(
    provider: &mut P,
    repairs: bool,
    start: impl Fn(&P) -> Result<T, Error>,
    repair: impl FnOnce(bool) -> Result<P, Error>,
) -> (Result<T, Error>, bool) {
    let stale = |error: Error| match error.stale_core() {
        true => Error::StaleCore(Box::new(error)),
        false => error,
    };
    let error = match start(provider) {
        Err(error) if error.stale_core() || error.lost() => error,
        started => return (started, false),
    };
    if !repairs {
        return (Err(stale(error)), false);
    }
    let restart = error.stale_core();
    if restart {
        tracing::warn!(%error, "Restarting this computer's herdr-core, which cannot start terminals");
    }
    match repair(restart) {
        Ok(fresh) => {
            *provider = fresh;
            (start(provider).map_err(stale), true)
        }
        Err(failed) if restart => (Err(Error::StaleCoreRestart(Box::new(failed))), false),
        // A lost link with no core to join: the start fails as it did.
        Err(_) => (Err(error), false),
    }
}

impl crate::SheprdWindow {
    /// Says why a terminal did not start. A stale core gets a toast that
    /// stays long enough to read, with the command to run on its own line;
    /// any other failure the usual flash.
    pub(super) fn show_start_failure(&mut self, error: &Error, cx: &mut Context<Self>) {
        let Some(advice) = advice(error) else {
            let reason = error.to_string();
            self.show_flash(
                Flash::warning(fl!("core-terminals-start-failed", reason = reason)),
                cx,
            );
            return;
        };
        let notice = stale_notice(advice, Instant::now());
        self.endpoints[self.selected_endpoint]
            .toasts
            .receive([notice]);
        cx.notify();
    }
}

/// What the stale-core toast asks of the user, or `None` for another error.
fn advice(error: &Error) -> Option<String> {
    match error {
        Error::StaleCore(_) => Some(fl!("core-terminals-stale-body")),
        Error::StaleCoreRestart(reason) => Some(fl!(
            "core-terminals-stale-restart-failed",
            reason = reason.to_string()
        )),
        _ => None,
    }
}

/// The command that restarts a core, as the error messages name it.
const RESTART: &str = "herdr-core server restart";

fn stale_notice(advice: String, now: Instant) -> Notice {
    use sheprd_client::protocol::{SemanticNotification, SemanticNotificationKind};
    let title = fl!("core-terminals-stale-title");
    // The command is the shell's, the same in every language.
    // Windows finds `herdr-core.exe` from this name too.
    let body = format!("{advice}\n{RESTART}");
    let notification = SemanticNotification {
        kind: SemanticNotificationKind::NeedsAttention,
        title: title.clone(),
        body: Some(body.clone()),
        sound: None,
        agent: None,
        workspace_id: None,
        tab_id: None,
        pane_id: None,
        position: None,
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let notice = Notice::local_feedback_multiline(notification, now);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let notice = Notice::local_feedback(notification, now);
    // The app's own Fluent messages, kept as written.
    notice.with_message(title, body)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
