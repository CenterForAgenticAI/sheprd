//! `share`: runs a single read-only session-sharing action against the daemon
//! running on this computer, for Sheprd on another computer connecting over
//! SSH. Reads one JSON [`HostRequest`] on stdin and prints one JSON
//! [`HostResponse`] line on stdout, or prints nothing when no daemon answers.

use crate::control::{
    self, ErrorCode, Request, Response,
    sharing::{
        HostError, HostRequest, HostResponse, ShareCard, ShareMode, listening_relays,
        relay_static_max,
    },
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
            endpoint,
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
            let mut static_max = relay_static_max(&status);
            for relay in &relays {
                if !static_max.contains_key(relay)
                    && let Ok(Response::ShareRelayInfo {
                        static_share_max_secs: Some(secs),
                        ..
                    }) = send(&Request::ShareRelayInfo {
                        relay: Some(relay.clone()),
                    })
                {
                    static_max.insert(relay.clone(), secs);
                }
            }
            let (preview, preview_error) = match send(&Request::SharePreview {
                pane: pane.clone(),
                mode: ShareMode::Live,
                history,
                include_tools,
                card: ShareCard::None,
                lifetime_secs: None,
                endpoint,
                source: None,
            }) {
                Ok(Response::SharePreview(preview)) => (Some(preview), None),
                Ok(_) => (None, Some(unexpected())),
                Err(control::Error::Connect(_)) => return None,
                Err(error) => (None, Some(host_error(error))),
            };
            // Do not attach shares from another session's same-named pane when
            // this daemon does not own the requested chat endpoint.
            let unresolvable = preview_error.as_ref().is_some_and(|error| {
                matches!(error.code, ErrorCode::UnknownChat | ErrorCode::Unsupported)
            });
            let active = if unresolvable {
                Vec::new()
            } else {
                match send(&Request::ShareList) {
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
                }
            };
            Some(HostResponse::Probe {
                relays,
                relay_static_max: static_max,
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
            endpoint,
            mode,
            history,
            include_tools,
            card,
            lifetime_secs,
        } => match send(&Request::SharePreview {
            pane,
            mode,
            history,
            include_tools,
            card,
            lifetime_secs,
            endpoint,
            source: None,
        }) {
            Ok(Response::SharePreview(preview)) => Some(HostResponse::Preview(preview)),
            Ok(_) => Some(HostResponse::Error(unexpected())),
            Err(control::Error::Connect(_)) => None,
            Err(error) => Some(HostResponse::Error(host_error(error))),
        },
        HostRequest::Create {
            pane,
            endpoint,
            mode,
            history,
            include_tools,
            card,
            card_token,
            lifetime_secs,
            relay,
        } => match send(&Request::ShareCreate {
            pane,
            mode,
            history,
            include_tools,
            card,
            card_token,
            lifetime_secs,
            relay,
            endpoint,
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
            port_held_by: None,
            local_reached: Vec::new(),
            addresses: Vec::new(),
            fingerprint: "AA:BB".into(),
            computer: "m4max".into(),
            herdr: true,
            chats: 1,
            devices: 0,
            connected: 0,
            github_asks: 0,
            voice_asks: 0,
            shares: Default::default(),
            relays,
            web: None,
            hooks: None,
        }
    }

    #[test]
    fn probe_collects_https_relays_filtered_shares_and_preview() {
        let matching = ShareSummary {
            share: Uuid::new_v4(),
            pane: "w1:p1".into(),
            mode: ShareMode::Live,
            history: ShareHistory::FromNow,
            include_tools: false,
            created_ms: 100,
            expires_ms: 200,
            grants: 1,
            relay: "https://listening.example.test".into(),
            card: ShareCard::None,
            viewers: 0,
        };
        let other = ShareSummary {
            pane: "w1:p2".into(),
            ..matching.clone()
        };
        let expected_endpoint = sheprd_chat_protocol::EndpointId::random();
        let answer = run_with(
            HostRequest::Probe {
                pane: "w1:p1".into(),
                endpoint: Some(expected_endpoint.clone()),
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |req| match req {
                Request::Status => Ok(Response::Status(status_with_relays())),
                Request::ShareRelayInfo { relay } => Ok(Response::ShareRelayInfo {
                    relay: relay.clone().unwrap_or_default(),
                    static_share_max_secs: None,
                }),
                Request::ShareList => Ok(Response::Shares {
                    shares: vec![matching.clone(), other.clone()],
                }),
                Request::SharePreview {
                    pane,
                    endpoint,
                    source,
                    ..
                } => {
                    assert_eq!(pane, "w1:p1");
                    assert_eq!(endpoint.as_ref(), Some(&expected_endpoint));
                    assert!(source.is_none());
                    Ok(Response::SharePreview(SharePreview {
                        entries: Vec::new(),
                        truncated: false,
                        total_entries: 0,
                        card: None,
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
                relay_static_max: Default::default(),
                active: vec![matching],
                preview: Some(SharePreview {
                    entries: Vec::new(),
                    truncated: false,
                    total_entries: 0,
                    card: None,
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
                endpoint: None,
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |_| Err(control::Error::Connect(std::io::Error::other("refused"))),
        );
        assert_eq!(answer, None);
    }

    #[test]
    fn probe_preserves_unknown_chat_code_and_omits_unrelated_active_shares() {
        let answer = run_with(
            HostRequest::Probe {
                pane: "w1:p1".into(),
                endpoint: Some(sheprd_chat_protocol::EndpointId::random()),
                history: ShareHistory::FromNow,
                include_tools: false,
            },
            |req| match req {
                Request::Status => Ok(Response::Status(status_with_relays())),
                Request::ShareRelayInfo { relay } => Ok(Response::ShareRelayInfo {
                    relay: relay.clone().unwrap_or_default(),
                    static_share_max_secs: None,
                }),
                Request::ShareList => {
                    panic!("ShareList must not run when SharePreview returned UnknownChat")
                }
                Request::SharePreview { .. } => Err(control::Error::Daemon {
                    code: ErrorCode::UnknownChat,
                    message: "no connected chat in pane w1:p1".into(),
                }),
                _ => panic!("unexpected request"),
            },
        );
        match answer {
            Some(HostResponse::Probe {
                active,
                preview: None,
                preview_error: Some(err),
                ..
            }) => {
                assert!(active.is_empty());
                assert_eq!(err.code, ErrorCode::UnknownChat);
            }
            other => panic!("unexpected answer: {other:?}"),
        }
    }
}
