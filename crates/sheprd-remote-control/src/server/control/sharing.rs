//! Control-socket handlers for read-only shared sessions, running on the
//! daemon's Tokio runtime from a control client thread.

use crate::{
    control::{ErrorCode, Request, Response},
    sharing::{GrantId, ShareId, service::ServiceError},
    web::Shared,
};
use std::time::Duration;
use tokio::runtime::Handle;

pub(crate) fn handles(request: &Request) -> bool {
    matches!(
        request,
        Request::ShareList
            | Request::SharePreview { .. }
            | Request::ShareCreate { .. }
            | Request::ShareRevoke { .. }
            | Request::ShareStopAll
    )
}

pub(crate) fn answer(state: &Shared, runtime: &Handle, request: Request) -> Response {
    let Some(sharing) = state.sharing.as_ref() else {
        return Response::Error {
            code: ErrorCode::Unsupported,
            message: "session sharing is unavailable on this daemon".into(),
        };
    };
    match request {
        Request::ShareList => Response::Shares {
            shares: sharing.list(),
        },
        Request::SharePreview {
            pane,
            history,
            include_tools,
            card,
            lifetime_secs,
            endpoint,
            source,
        } => {
            let policy = crate::sharing::service::Policy {
                history,
                include_tools,
                card,
            };
            // The card shows when the link would expire if shared now.
            let expires_ms = lifetime_secs.map(|secs| {
                crate::web::now_ms().saturating_add(
                    Duration::from_secs(secs)
                        .min(crate::sharing::MAX_LIFETIME)
                        .as_millis() as u64,
                )
            });
            let result = match source.as_ref() {
                Some(source) => {
                    runtime.block_on(sharing.preview_remote(source, &pane, policy, expires_ms))
                }
                None => sharing.preview(&state.hub, &pane, endpoint.as_ref(), policy, expires_ms),
            };
            match result {
                Ok(preview) => Response::SharePreview(preview),
                Err(error) => map_error(error),
            }
        }
        Request::ShareCreate {
            pane,
            history,
            include_tools,
            card,
            card_token,
            lifetime_secs,
            relay,
            endpoint,
            source,
        } => {
            let request = crate::sharing::service::CreateRequest {
                pane: &pane,
                endpoint: endpoint.as_ref(),
                history,
                include_tools,
                card,
                card_token: card_token.as_deref(),
                lifetime: Duration::from_secs(lifetime_secs),
                relay: relay.as_deref(),
                source: source.as_ref(),
            };
            match runtime.block_on(sharing.create(&state.hub, state.relay.as_deref(), request)) {
                Ok(created) => Response::ShareCreated(created),
                Err(error) => map_error(error),
            }
        }
        Request::ShareRevoke { share, grant } => {
            match runtime.block_on(sharing.revoke(ShareId(share), grant.map(GrantId))) {
                Ok(()) => Response::Done,
                Err(error) => map_error(error),
            }
        }
        Request::ShareStopAll => match runtime.block_on(sharing.stop_all()) {
            Ok(()) => Response::Done,
            Err(error) => map_error(ServiceError::Sharing(error)),
        },
        _ => Response::Error {
            code: ErrorCode::Unsupported,
            message: "unexpected sharing request".into(),
        },
    }
}

fn map_error(error: ServiceError) -> Response {
    let code = match &error {
        ServiceError::UnknownChat(_) => ErrorCode::UnknownChat,
        ServiceError::NoRelays => ErrorCode::NoRelays,
        ServiceError::UnknownShare => ErrorCode::UnknownShare,
        ServiceError::NotReady
        | ServiceError::RemoteAttach(_)
        | ServiceError::Sharing(_)
        | ServiceError::Relay(_) => ErrorCode::Other,
    };
    Response::Error {
        code,
        message: error.to_string(),
    }
}
