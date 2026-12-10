//! A usable terminal connection can still fail the local Git trust checks,
//! or run its panes without the app's macOS privacy access. Keep that
//! diagnosis separate from transport failure until the UI presents it.
use super::UntrustedEndpoint;
use crate::i18n::fl;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocalPeerWarning(Kind);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Endpoint {
        reason: UntrustedEndpoint,
        socket: PathBuf,
    },
    /// The daemon's starter quit, so macOS no longer applies the app's
    /// privacy access to its panes (#1251).
    /// `session` is the named local session, `None` for the default one.
    #[cfg(target_os = "macos")]
    PrivacyAccess { session: Option<String> },
}

impl LocalPeerWarning {
    pub(crate) fn new(reason: UntrustedEndpoint, socket: PathBuf) -> Self {
        Self(Kind::Endpoint { reason, socket })
    }

    /// The local daemon of `session` (`None` for the default one) was
    /// started by an instance of this app that has quit.
    #[cfg(target_os = "macos")]
    pub(crate) fn privacy_access(session: Option<&str>) -> Self {
        Self(Kind::PrivacyAccess {
            session: session.map(str::to_owned),
        })
    }

    pub(crate) fn notice(&self, now: std::time::Instant) -> crate::notifications::Notice {
        use sheprd_client::protocol::{SemanticNotification, SemanticNotificationKind};
        let (title, body) = match &self.0 {
            Kind::Endpoint { reason, socket } => {
                (fl!("daemon-warning-title"), endpoint_body(*reason, socket))
            }
            #[cfg(target_os = "macos")]
            Kind::PrivacyAccess { session } => (
                fl!("daemon-warning-privacy-title"),
                privacy_body(session.as_deref()),
            ),
        };
        crate::notifications::Notice::local_feedback_multiline(
            SemanticNotification {
                kind: SemanticNotificationKind::NeedsAttention,
                title: title.clone(),
                body: Some(body.clone()),
                sound: None,
                agent: None,
                workspace_id: None,
                tab_id: None,
                pane_id: None,
                position: None,
            },
            now,
        )
        // The cleanup above is for daemon text. This is the app's own: Fluent
        // messages, whose direction marks a right-to-left language needs, and
        // a command whose path `body` already refused when it was unsafe.
        .with_message(title, body)
    }

    #[cfg(test)]
    fn body(&self) -> String {
        match &self.0 {
            Kind::Endpoint { reason, socket } => endpoint_body(*reason, socket),
            #[cfg(target_os = "macos")]
            Kind::PrivacyAccess { session } => privacy_body(session.as_deref()),
        }
    }
}

fn endpoint_body(reason: UntrustedEndpoint, socket: &std::path::Path) -> String {
    use UntrustedEndpoint::*;
    let path = match reason {
        DirectoryPermissions => socket.parent().unwrap_or(socket),
        _ => socket,
    };
    // Do not turn a lossy, sanitized, or truncated path into a command.
    let quoted = path.to_str().and_then(safe_quote);
    let command = if quoted.is_some() { "yes" } else { "no" };
    let advice = match reason {
        DirectoryPermissions => fl!("daemon-warning-directory-permissions", command = command),
        SocketPermissions => fl!("daemon-warning-socket-permissions", command = command),
        PeerUser => fl!("daemon-warning-peer-user"),
        NotSocket => fl!("daemon-warning-not-socket"),
        OtherSocket => fl!("daemon-warning-other-socket"),
    };
    // The command is the shell's, the same in every language.
    let mode = match reason {
        DirectoryPermissions => Some("o-w"),
        SocketPermissions => Some("go-w"),
        PeerUser | NotSocket | OtherSocket => None,
    };
    match (mode, quoted) {
        (Some(mode), Some(path)) => format!("{advice}\nchmod -- {mode} {path}"),
        _ => advice,
    }
}

/// How to stop the server of `session` (`None` for the default one). The
/// command always names its session: a bare `herdr server stop` stops the
/// default session's server from an outside terminal, or the pane's own from
/// a pane, either of which can end unrelated panes and leave this one running.
#[cfg(target_os = "macos")]
fn privacy_body(session: Option<&str>) -> String {
    // Herdr's name for the session `--session` omitted.
    let name = session.unwrap_or("default");
    // The command is the shell's, the same in every language.
    // i18n: data
    let command = safe_quote(name).map(|name| format!("herdr --session {name} server stop"));
    let shown = if command.is_some() { "yes" } else { "no" };
    let advice = fl!("daemon-warning-privacy-body", command = shown);
    match command {
        Some(command) => format!("{advice}\n{command}"),
        None => advice,
    }
}

/// `text` quoted for a shell, unless it is too long or holds characters a
/// notice would sanitize, so a shown command always runs as displayed.
fn safe_quote(text: &str) -> Option<String> {
    Some(text)
        .filter(|text| text.len() <= 200 && !text.chars().any(crate::notifications::unsafe_char))
        .map(sheprd_client::shell_quote)
        .filter(|quoted| quoted.len() <= 200)
}

#[cfg(test)]
mod tests;
