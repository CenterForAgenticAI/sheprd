//! `chat role`: the roles an agent can act in, and switching a chat's.
//!
//! The permission mode a role asks for is left out here: an agent runs this
//! command for itself, and only the person changes what it may do.

use super::{in_window, not_found, target_pane};
use crate::{
    control::protocol::{
        Caller, ErrorCode, Response,
        chat::{NO_ROLE, Reply, RoleInfo},
    },
    i18n::Localize,
    roles::Store,
};
use gpui::App;
use sheprd_chat_protocol::{Command, RoleBrief};

/// Lists the roles and the one `pane`'s chat acts in, having it act in the
/// one called `wanted` first when there is one.
pub(super) fn serve(
    caller: &Caller,
    pane: Option<String>,
    wanted: Option<String>,
    cx: &mut App,
) -> Response {
    in_window(caller, cx, move |view, window, cx| {
        let Some(pane) = target_pane(caller, pane, view, window, cx) else {
            return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
        };
        let Some(chat) = view.chats.pane(&pane).filter(|chat| chat.available()) else {
            return not_found(format!("Pane {pane} has no available chat"));
        };
        let known = Store::current(cx);
        let mut current = chat.role().map(|role| role.id.clone());
        let transcript = chat.session.transcript();
        let changed = wanted.is_some();
        if let Some(wanted) = wanted {
            if transcript.read_only || transcript.roles.is_none() {
                return Response::error(
                    ErrorCode::Unsupported,
                    format!("The chat in {pane} takes no roles; an older one does after a restart"),
                );
            }
            let ends = wanted.eq_ignore_ascii_case(NO_ROLE);
            if !ends && !view.config.features.agent_roles {
                return Response::error(
                    ErrorCode::Unsupported,
                    "Roles are turned off; the person turns them on in Settings > Roles",
                );
            }
            let lookup = || match wanted.strip_prefix("id:") {
                Some(id) => known.get(id),
                None => known.find(&wanted),
            };
            let role = if ends {
                None
            } else if let Some(kept) = lookup() {
                Some(RoleBrief {
                    modes: Vec::new(),
                    ..kept.brief.clone()
                })
            } else {
                let ids: Vec<&str> = known
                    .roles
                    .iter()
                    .map(|kept| kept.brief.role.id.as_str())
                    .collect();
                return Response::error(
                    ErrorCode::InvalidRequest,
                    format!(
                        "Unknown role `{wanted}`; roles are {}, or {NO_ROLE}",
                        ids.join(", ")
                    ),
                );
            };
            current = role.as_ref().map(|brief| brief.role.id.clone());
            let target = chat.target.clone();
            let command = Command::SetRole {
                role: role.map(Box::new),
            };
            if let Err(error) = view.chat_send_checked(&pane, &target, command, cx) {
                return Response::error(ErrorCode::Failed, error.localize());
            }
        }
        let roles = known
            .roles
            .iter()
            .map(|kept| RoleInfo {
                id: kept.brief.role.id.clone(),
                name: kept.brief.role.name.clone(),
                builtin: kept.builtin,
                edited: kept.edited,
            })
            .collect();
        Response::Chat {
            reply: Reply::Roles {
                pane_id: pane,
                current,
                changed,
                roles,
            },
        }
    })
}
