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
    #[cfg(target_os = "macos")]
    PrivacyAccess,
}

impl LocalPeerWarning {
    pub(crate) fn new(reason: UntrustedEndpoint, socket: PathBuf) -> Self {
        Self(Kind::Endpoint { reason, socket })
    }

    /// The local daemon was started by an instance of this app that has quit.
    #[cfg(target_os = "macos")]
    pub(crate) fn privacy_access() -> Self {
        Self(Kind::PrivacyAccess)
    }

    pub(crate) fn notice(&self, now: std::time::Instant) -> crate::notifications::Notice {
        use sheprd_client::protocol::{SemanticNotification, SemanticNotificationKind};
        let (title, body) = match &self.0 {
            Kind::Endpoint { reason, socket } => {
                (fl!("daemon-warning-title"), endpoint_body(*reason, socket))
            }
            #[cfg(target_os = "macos")]
            Kind::PrivacyAccess => (
                fl!("daemon-warning-privacy-title"),
                fl!("daemon-warning-privacy-body"),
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
            Kind::PrivacyAccess => fl!("daemon-warning-privacy-body"),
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
    let quoted = path
        .to_str()
        .filter(|path| path.len() <= 200 && !path.chars().any(crate::notifications::unsafe_char))
        .map(sheprd_client::shell_quote)
        .filter(|quoted| quoted.len() <= 200);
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

#[cfg(test)]
mod tests;
