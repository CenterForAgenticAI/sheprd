//! Read-only attachment to a remote host's chat for fallback session sharing
//! when the remote host's own `sheprd-remote-control` daemon cannot host the
//! share. Runs `sheprd-acp connect` or `sheprd-acp observe` over the host's
//! authenticated SSH or WSL transport using `sheprd-client`.

use crate::{
    control::sharing::{ShareAttach, ShareSource, ShareTransport},
    hub::Chat,
};
use sheprd_chat_protocol::EndpointId;
use std::{process::Command, sync::Arc, time::Duration};

/// How long to wait for the remote chat's first transcript snapshot.
const REMOTE_ATTACH_TIMEOUT: Duration = Duration::from_secs(10);

/// Directories checked for `sheprd-acp` / `herdr-acp` on POSIX hosts before
/// `PATH`, matching `sheprd-gpui`'s remote chat connector.
const REMOTE_PROGRAM_DIRS: &[&str] = &[
    "$HOME/.herdr/bin",
    "$HOME/.cargo/bin",
    "$HOME/.local/bin",
    "$HOME/Applications/Herdr.app/Contents/MacOS",
    "$HOME/Applications/Sheprd.app/Contents/MacOS",
    "/Applications/Herdr.app/Contents/MacOS",
    "/Applications/Sheprd.app/Contents/MacOS",
];

fn remote_program_script(args: &str) -> String {
    let candidates: String = ["sheprd-acp", "herdr-acp"]
        .into_iter()
        .flat_map(|program| {
            REMOTE_PROGRAM_DIRS
                .iter()
                .map(move |dir| format!("\"{dir}/{program}\" "))
                .chain(std::iter::once(format!("\"$(command -v {program})\" ")))
        })
        .collect();
    format!(
        "for p in {candidates}; do [ -x \"$p\" ] && exec \"$p\" {args}; done; \
         echo \"sheprd-acp is not installed here: install it in ~/.herdr/bin\" >&2; exit 127"
    )
}

fn valid_agent_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_pane_id(pane: &str) -> bool {
    !pane.is_empty() && pane.len() <= 128 && !pane.bytes().any(|byte| byte.is_ascii_control())
}

/// Validates `source` and constructs the child command speaking the attach
/// protocol over stdin/stdout, along with the chat's [`EndpointId`].
pub(crate) fn build_command(source: &ShareSource) -> Result<(EndpointId, Command), String> {
    let (endpoint, args) = match &source.attach {
        ShareAttach::Connect { endpoint } => (endpoint.clone(), format!("connect {endpoint}")),
        ShareAttach::Observe {
            agent,
            session_id,
            pid,
            started_ticks,
            pane,
        } => {
            if !valid_agent_name(agent) {
                return Err("invalid agent name for remote observation".into());
            }
            let uuid = uuid::Uuid::parse_str(session_id)
                .map_err(|_| "invalid session id for remote observation".to_owned())?;
            if !valid_pane_id(pane) {
                return Err("invalid pane id for remote observation".into());
            }
            let args = [
                "observe".to_owned(),
                agent.clone(),
                session_id.clone(),
                pid.to_string(),
                started_ticks.to_string(),
                "--pane".to_owned(),
                pane.clone(),
            ]
            .iter()
            .map(|arg| sheprd_client::shell_quote(arg))
            .collect::<Vec<_>>()
            .join(" ");
            (EndpointId::from(uuid), args)
        }
    };
    let script = remote_program_script(&args);
    let command = match &source.transport {
        ShareTransport::Ssh { target } => {
            sheprd_client::script_command(target, &script).map_err(|error| error.to_string())?
        }
        ShareTransport::Wsl { distro } => sheprd_client::wsl::script_command(distro, &script)
            .map_err(|error| error.to_string())?,
    };
    Ok((endpoint, command))
}

/// Attaches read-only to the remote chat named by `source` and waits for its
/// first transcript snapshot. Callers must call `chat.close()` when done.
pub(crate) async fn attach(
    pane: &str,
    source: &ShareSource,
) -> Result<(EndpointId, Arc<Chat>), String> {
    let (endpoint, command) = build_command(source)?;
    let chat = Chat::observe(pane.to_owned(), command)
        .map_err(|error| format!("could not start remote chat reader: {error}"))?;
    if !chat.opened(REMOTE_ATTACH_TIMEOUT).await {
        chat.close();
        return Err("the remote chat did not provide an initial transcript in time".into());
    }
    Ok((endpoint, chat))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn builds_ssh_connect_command_for_valid_target() {
        let endpoint = EndpointId::random();
        let source = ShareSource {
            transport: ShareTransport::Ssh {
                target: "m4max".into(),
            },
            attach: ShareAttach::Connect {
                endpoint: endpoint.clone(),
            },
        };
        let (resolved, command) = build_command(&source).unwrap();
        assert_eq!(resolved, endpoint);
        // Windows names the system OpenSSH by its full path, `ssh.exe`.
        let program = std::path::Path::new(command.get_program());
        assert_eq!(
            program.file_stem().and_then(|stem| stem.to_str()),
            Some("ssh")
        );
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|arg| arg == "m4max"));
        assert!(
            args.iter()
                .any(|arg| arg.contains(&format!("connect {endpoint}")))
        );
    }

    #[test]
    fn rejects_invalid_ssh_target_option_injection() {
        let source = ShareSource {
            transport: ShareTransport::Ssh {
                target: "-oProxyCommand=evil".into(),
            },
            attach: ShareAttach::Connect {
                endpoint: EndpointId::random(),
            },
        };
        assert!(build_command(&source).is_err());
    }

    #[test]
    fn builds_ssh_observe_command_and_validates_inputs() {
        let id = uuid::Uuid::new_v4();
        let source = ShareSource {
            transport: ShareTransport::Ssh {
                target: "m4max".into(),
            },
            attach: ShareAttach::Observe {
                agent: "claude".into(),
                session_id: id.to_string(),
                pid: 42,
                started_ticks: 99,
                pane: "w1:p1".into(),
            },
        };
        let (resolved, command) = build_command(&source).unwrap();
        assert_eq!(resolved, EndpointId::from(id));
        let joined = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("observe"));
        assert!(joined.contains("claude"));

        let bad_agent = ShareSource {
            transport: ShareTransport::Ssh {
                target: "m4max".into(),
            },
            attach: ShareAttach::Observe {
                agent: "claude;rm -rf /".into(),
                session_id: id.to_string(),
                pid: 42,
                started_ticks: 99,
                pane: "w1:p1".into(),
            },
        };
        assert!(build_command(&bad_agent).is_err());
    }
}
