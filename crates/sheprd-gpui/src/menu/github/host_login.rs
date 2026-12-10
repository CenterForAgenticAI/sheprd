// i18n: migrated
//! Signing a saved SSH device's own GitHub CLI in from this computer, for
//! someone who is not at that device: `gh auth login` runs there over SSH,
//! its one-time code shows here, and it is approved in this computer's
//! browser. `gh` then keeps the sign-in in its config file, which SSH can
//! read, and the device's account switches to it.
//!
//! Cancelling ends the SSH command here; `gh` on the device, which reads no
//! input, keeps waiting until GitHub's code expires (15 minutes) and then
//! exits without saving anything.

use super::Action;
use crate::{SheprdWindow, fonts::StyledFont, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_client::ScriptLimits;
use sheprd_github::cli::host::{login_code, login_missing, login_script};
use std::{
    io::Write,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// What `gh auth login` may print: a few lines of instructions.
const OUTPUT: u64 = 64 * 1024;
/// GitHub's device codes last 15 minutes; `gh` says nothing while it waits.
const IDLE: Duration = Duration::from_secs(16 * 60);
/// How often the page looks for the code until `gh` prints it, which only
/// the SSH worker sees.
const CODE_POLL: Duration = Duration::from_millis(50);

/// A device's GitHub CLI sign-in under way.
pub(crate) struct HostLogin {
    /// The device's endpoint ID.
    pub(super) endpoint: String,
    output: Arc<Mutex<Vec<u8>>>,
    cancelled: Arc<AtomicBool>,
    _task: Task<()>,
    /// Redraws the page once the code is printed.
    _watch: Task<()>,
}

impl Drop for HostLogin {
    fn drop(&mut self) {
        // Closing the page or cancelling ends `gh` on the device.
        self.cancelled.store(true, Ordering::Release);
    }
}

impl HostLogin {
    /// A sign-in on `endpoint` that printed `output` and runs nothing.
    #[cfg(test)]
    pub(super) fn fixture(endpoint: &str, output: &[u8]) -> Self {
        Self {
            endpoint: endpoint.into(),
            output: Arc::new(Mutex::new(output.to_vec())),
            cancelled: Arc::new(AtomicBool::new(false)),
            _task: Task::ready(()),
            _watch: Task::ready(()),
        }
    }

    /// The code to enter on GitHub, once `gh` printed it.
    pub(super) fn code(&self) -> Option<String> {
        login_code(&self.output.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Keeps what the script prints for the page to read while it runs.
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let room =
            usize::try_from(OUTPUT).unwrap_or(usize::MAX) - output.len().min(OUTPUT as usize);
        output.extend_from_slice(&bytes[..bytes.len().min(room)]);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SheprdWindow {
    /// The sign-in under way for the device the GitHub page shows.
    pub(super) fn github_host_login(&self) -> Option<&HostLogin> {
        let host = self.github_host()?;
        self.menu
            .github_host_login
            .as_ref()
            .filter(|login| login.endpoint == host)
    }

    /// Whether the page offers to sign the shown device's GitHub CLI in:
    /// its CLI answered without a sign-in SSH can read.
    pub(super) fn offers_github_host_login(&self) -> bool {
        self.menu.github_account.is_none()
            && self.github_host().is_some()
            && self.github_auth().github_cli_unavailable()
    }

    /// Run `gh auth login` on the shown device.
    pub(super) fn start_github_host_login(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.github_host().map(str::to_owned) else {
            return;
        };
        let Some(endpoint) = self.endpoints.iter().find(|endpoint| endpoint.id == id) else {
            return;
        };
        let Ok(host) = crate::teleport::Host::new(&endpoint.connection.target) else {
            return;
        };
        if let Some(auth) = self.menu.github_hosts.get_mut(&id) {
            auth.message = None;
            auth.failed = false;
        }
        let output = Arc::new(Mutex::new(Vec::new()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let run = {
            let (output, cancelled) = (output.clone(), cancelled.clone());
            cx.background_executor().spawn(async move {
                host.stream(
                    &login_script(),
                    &[][..],
                    Sink(output),
                    ScriptLimits {
                        output: OUTPUT,
                        idle: IDLE,
                    },
                    &cancelled,
                )
            })
        };
        let watch = self.watch_github_host_login_code(output.clone(), cx);
        let endpoint = id.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = run.await;
            let _ = this.update(cx, |view, cx| {
                view.finish_github_host_login(&endpoint, result, cx)
            });
        });
        self.menu.github_host_login = Some(HostLogin {
            endpoint: id,
            output,
            cancelled,
            _task: task,
            _watch: watch,
        });
    }

    /// `gh` prints its code, then waits for approval: redraws the page as
    /// soon as the code is in `output`, rather than when the command ends.
    pub(super) fn watch_github_host_login_code(
        &self,
        output: Arc<Mutex<Vec<u8>>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CODE_POLL).await;
                let printed =
                    login_code(&output.lock().unwrap_or_else(PoisonError::into_inner)).is_some();
                if printed {
                    let _ = this.update(cx, |_, cx| cx.notify());
                    return;
                }
            }
        })
    }

    pub(super) fn finish_github_host_login(
        &mut self,
        id: &str,
        result: sheprd_client::Result<u64>,
        cx: &mut Context<Self>,
    ) {
        let Some(login) = self
            .menu
            .github_host_login
            .take_if(|login| login.endpoint == id)
        else {
            return;
        };
        let output = login
            .output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let config = self.config.github.clone();
        let Some(auth) = self.menu.github_hosts.get_mut(id) else {
            return;
        };
        match result {
            // Signed in: this device's account now reads it.
            Ok(_) => auth.use_github_cli(&config),
            Err(error) => {
                tracing::debug!(%error, "GitHub CLI sign-in on a device ended");
                auth.failed = true;
                auth.message = Some(if login_missing(&output) {
                    fl!("error-github-cli-host-missing")
                } else {
                    fl!("github-menu-host-login-failed")
                });
            }
        }
        cx.notify();
    }

    /// Stop the sign-in; dropping it ends `gh` on the device.
    pub(super) fn cancel_github_host_login(&mut self) {
        self.menu.github_host_login = None;
    }

    pub(super) fn github_host_login_actions(&self, login: &HostLogin) -> Vec<Action> {
        let mut actions = vec![Action::GitLab, Action::AzureDevOps];
        if login.code().is_some() {
            actions.extend([Action::Copy, Action::Open]);
        }
        actions.extend([Action::CancelHostLogin, Action::Close]);
        actions
    }

    /// The code and where to enter it, or that `gh` is starting.
    pub(super) fn render_github_host_login(
        &self,
        device: &str,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let login = self.github_host_login()?;
        let theme = &self.theme;
        let block = div()
            .debug_selector(|| "github-host-login".into())
            .mt(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.));
        let Some(code) = login.code() else {
            return Some(
                block.child(
                    div()
                        .text_color(rgb(theme.muted))
                        .child(fl!("github-menu-host-login-starting", device = device)),
                ),
            );
        };
        Some(
            block
                .child(div().child(fl!("github-menu-host-login-code", device = device)))
                .child(
                    div()
                        .p(px(16.))
                        .rounded(px(crate::config::corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .bg(rgb(theme.background))
                        .child(
                            div()
                                .debug_selector(|| "github-host-login-code".into())
                                .text_font(&self.config.terminal)
                                .text_size(px(24.))
                                .line_height(px(32.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::sidebar::label_text(&code)),
                        )
                        .child(div().mt(px(12.)).child(self.github_button(
                            Action::Copy,
                            &fl!("github-menu-copy-code"),
                            cx,
                        ))),
                )
                .child(
                    div()
                        .text_color(rgb(theme.muted))
                        .child("github.com/login/device"), // i18n: data
                )
                // The device chose the code: GitHub's page names the app it
                // approves.
                .child(
                    div()
                        .debug_selector(|| "github-host-login-verify".into())
                        .text_color(rgb(theme.muted))
                        .child(fl!("github-menu-host-login-verify", device = device)),
                ),
        )
    }
}
