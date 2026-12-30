//! What `chat role` prints.

use super::{Output, Reply};
use crate::{control::protocol::chat::NO_ROLE, notifications::safe_text};

/// The roles, one a line with the chat's own marked, or what it switched to.
pub(super) fn format(reply: &Reply) -> crate::Result<Output> {
    let Reply::Roles {
        pane_id,
        current,
        changed,
        roles,
    } = reply
    else {
        return Err(super::unexpected(super::Response::Chat {
            reply: reply.clone(),
        }));
    };
    let json = serde_json::json!({
        "pane_id": pane_id,
        "role": current,
        "changed": changed,
        "roles": roles,
    });
    if *changed {
        let role = current.as_deref().unwrap_or("no role");
        let text = format!("{pane_id}: {role}, from the next prompt");
        return Output::data(text, &json);
    }
    let mark = |chosen: bool| if chosen { "*" } else { " " };
    let mut lines = vec![format!("{} {NO_ROLE}", mark(current.is_none()))];
    lines.extend(roles.iter().map(|role| {
        let chosen = current.as_ref() == Some(&role.id);
        let name = safe_text(&role.name, 80);
        let prefix = if role.id == NO_ROLE { "id:" } else { "" };
        format!("{} {prefix}{}  {name}", mark(chosen), role.id)
    }));
    Output::data(lines.join("\n"), &json)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::control::protocol::chat::RoleInfo;

    fn reply(current: Option<&str>, changed: bool) -> Reply {
        Reply::Roles {
            pane_id: "p1".into(),
            current: current.map(str::to_owned),
            changed,
            roles: vec![RoleInfo {
                id: "reviewer".into(),
                name: "Reviewer".into(),
                builtin: true,
                edited: false,
            }],
        }
    }

    #[test]
    fn an_existing_none_file_has_a_selectable_id() {
        let mut list = reply(Some(NO_ROLE), false);
        if let Reply::Roles { roles, .. } = &mut list {
            roles[0].id = NO_ROLE.into();
        }
        assert_eq!(format(&list).unwrap().text, "  none\n* id:none  Reviewer");
    }

    #[test]
    fn the_roles_mark_the_one_in_use() {
        let text = |reply: Reply| format(&reply).unwrap().text;
        assert_eq!(text(reply(None, false)), "* none\n  reviewer  Reviewer");
        assert_eq!(
            text(reply(Some("reviewer"), false)),
            "  none\n* reviewer  Reviewer"
        );
        assert_eq!(
            text(reply(Some("reviewer"), true)),
            "p1: reviewer, from the next prompt"
        );
    }
}
