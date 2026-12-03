//! `share`: runs a single read-only session-sharing action against the daemon
//! running on this computer, for Sheprd on another computer connecting over
//! SSH. Reads one JSON [`HostRequest`] on stdin and prints one JSON
//! [`HostResponse`] line on stdout, or prints nothing when no daemon answers.

use crate::control::{
    self, ErrorCode, Request, Response,
    sharing::{HostError, HostRequest, HostResponse, listening_relays},
};
use std::path::Path;

/// Runs `request` against the daemon whose state lives in `state_dir`.
/// Returns `None` when no daemon answers at the control socket. Blocking.
pub fn run(state_dir: &Path, request: HostRequest) -> Option<HostResponse> {
    let address = control::address(state_dir);
    run_with(request, |req| control::request(&address, req))
}

fn run_with(
    request: HostRequest,
    mut send: impl FnMut(&Request) -> Result<Response, control::Error>,
) -> Option<HostResponse> {
    match request {
        HostRequest::Probe {
            pane,
            history,
            include_tools,
        } => {
            let status = match send(&Request::Status) {
                Ok(Response::Status(status)) => status,
                Ok(_) => return Some(HostResponse::Error(unexpected())),
                Err(control::Error::Connect(_)) => return None,
                Err(error) => return Some(HostResponse::Error(host_error(error))),
            };
            let relays = listening_relays(&status);
            let active = match send(&Request::ShareList) {
                Ok(Response::Shares { shares }) => shares
                    .into_iter()
                    .filter(|share| share.pane == pane)
                    .collect(),
                Err(control::Error::Connect(_)) => return None,
                Err(control::Error::Daemon {
                    code: ErrorCode::Unsupported,
                    message,
                }) => {
                    return Some(HostResponse::Error(HostError {
                        code: ErrorCode::Unsupported,
                        message,
                    }));
                }
                _ => Vec::new(),
            };
            let (preview, preview_error) = match send(&Request::SharePreview {
                pane,
                history,
                include_tools,
                source: None,
            }) {
                Ok(Response::SharePreview(preview)) => (Some(preview), None),
                Ok(_) => (None, Some(unexpected())),
                Err(control::Error::Connect(_)) => return None,
                Err(error) => (None, Some(host_error(error))),
            };
            Some(HostResponse::Probe {
                relays,
                active,
                preview,
                preview_error,
            })
        }
        HostRequest::List => match send(&Request::ShareList) {
            Ok(Response::Shares { shares }) => Some(HostResponse::List { shares }),
            Ok(_) => Some(HostResponse::Error(unexpected())),
            Err(control::Error::Connect(_)) => None,
            Err(error) => Some(HostResponse::Error(host_error(error))),
        },
        HostRequest::Preview {
            pane,
            history,
            include_tools,
        } => match send(&Request::SharePreview {
            pane,
            history,
            include_tools,
            source: None,
        }) {
            Ok(Response::SharePreview(preview)) => Some(HostResponse::Preview(preview)),
            Ok(_) => Some(HostResponse::Error(unexpected())),
            Err(control::Error::Connect(_)) => None,
            Err(error) => Some(HostResponse::Error(host_error(error))),
        },
        HostRequest::Create {
            pane,
            history,
            include_tools,
            lifetime_secs,
            relay,
        } => match send(&Request::ShareCreate {
            pane,
            history,
            include_tools,
            lifetime_secs,
            relay,
            source: None,
        }) {
            Ok(Response::ShareCreated(created)) => Some(HostResponse::Created(created)),
            Ok(_) => Some(HostResponse::Error(unexpected())),
            Err(control::Error::Connect(_)) => None,
            Err(error) => Some(HostResponse::Error(host_error(error))),
        },
        HostRequest::Revoke { share, grant } => {
            match send(&Request::ShareRevoke { share, grant }) {
                Ok(Response::Done) => Some(HostResponse::Done),
                Ok(_) => Some(HostResponse::Error(unexpected())),
                Err(control::Error::Connect(_)) => None,
                Err(error) => Some(HostResponse::Error(host_error(error))),
            }
        }
    }
}

fn host_error(error: control::Error) -> HostError {
    match error {
        control::Error::Daemon { code, message } => HostError { code, message },
        other => HostError {
            code: ErrorCode::Other,
            message: other.to_string(),
        },
    }
}

fn unexpected() -> HostError {
    HostError {
        code: ErrorCode::Other,
        message: "the remote control daemon returned an unexpected answer".into(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::control::{
        RelayState, RelayStatus, Status,
        sharing::{ShareHistory, SharePreview, ShareSummary},
    };
    use std::collections::BTreeMap;
    use uuid::Uuid;

    fn status_with_relays() -> Status {
        let mut relays = BTreeMap::new();
        relays.insert(
            "http://127.0.0.1:8080".into(),
            RelayStatus::from(RelayState::Listening { rtt_ms: Some(1) }),
        );
        relays.insert(
            "https://configured.example.test".into(),
            RelayStatus::from(RelayState::Connecting),
        );
        relays.insert(
            "https://listening.example.test".into(),
            RelayStatus::from(RelayState::Listening { rtt_ms: Some(9) }),
        );
        Status {
            boot_id: String::new(),
            address_details: Default::default(),
            version: "0.1.0".into(),
            port: 7443,
            addresses: Vec::new(),
            fingerprint: "AA:BB".into(),
            computer: "m4max".into(),
            herdr: true,
            chats: 1,
            devices: 0,
            connected: 0,
            github_asks: 0,
            voice_asks: 0,
            relays,
        }
    }

    #[test]
    fn probe_collects_https_relays_filtered_shares_and_preview() {
        let matching = ShareSummary {
            share: Uuid::new_v4(),
            pane: "w1:p1".into(),
            history: ShareHistory::FromNow,
            include_tools: false,
            created_ms: 100,
            expires_ms: 200,
            grants: 1,
            relay: "https://listening.example.test".into(),
        };
        let other = ShareSummary {
            pane: "w1:p2".into(),
            ..matching.clone()
        };
        let answer = run_with(
            HostRequest::Probe {
                pane: "w1:p1".into(),
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |req| match req {
                Request::Status => Ok(Response::Status(status_with_relays())),
                Request::ShareList => Ok(Response::Shares {
                    shares: vec![matching.clone(), other.clone()],
                }),
                Request::SharePreview { pane, source, .. } => {
                    assert_eq!(pane, "w1:p1");
                    assert!(source.is_none());
                    Ok(Response::SharePreview(SharePreview {
                        entries: Vec::new(),
                        truncated: false,
                        total_entries: 0,
                    }))
                }
                _ => panic!("unexpected request: {req:?}"),
            },
        );
        assert_eq!(
            answer,
            Some(HostResponse::Probe {
                relays: vec![
                    "https://listening.example.test".into(),
                    "https://configured.example.test".into(),
                ],
                active: vec![matching],
                preview: Some(SharePreview {
                    entries: Vec::new(),
                    truncated: false,
                    total_entries: 0,
                }),
                preview_error: None,
            })
        );
    }

    #[test]
    fn probe_returns_none_when_no_daemon_answers() {
        let answer = run_with(
            HostRequest::Probe {
                pane: "w1:p1".into(),
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |_| Err(control::Error::Connect(std::io::Error::other("refused"))),
        );
        assert_eq!(answer, None);
    }

    #[test]
    fn probe_preserves_unknown_chat_code_for_fallback() {
        let answer = run_with(
            HostRequest::Probe {
                pane: "w1:missing".into(),
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |req| match req {
                Request::Status => Ok(Response::Status(status_with_relays())),
                Request::ShareList => Ok(Response::Shares { shares: Vec::new() }),
                Request::SharePreview { .. } => Err(control::Error::Daemon {
                    code: ErrorCode::UnknownChat,
                    message: "no connected chat in pane w1:missing".into(),
                }),
                _ => panic!("unexpected request"),
            },
        );
        match answer {
            Some(HostResponse::Probe {
                preview: None,
                preview_error: Some(err),
                ..
            }) => assert_eq!(err.code, ErrorCode::UnknownChat),
            other => panic!("unexpected answer: {other:?}"),
        }
    }
}
