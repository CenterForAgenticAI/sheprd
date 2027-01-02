//! Commits that wait for the person before this computer signs them
//! (`docs/remote-signing-plan.md`). Git's signing helper asks over the attach
//! socket; the command is acknowledged once the person answers from any
//! client. Auto accepting never answers one, and one whose helper went away
//! is withdrawn.

use super::{ConnId, Session, Update};
use sheprd_chat_protocol::{
    COMMIT_DENY, COMMIT_SIGN, Change, CommandId, CommitAsk, MAX_COMMITS_WAITING, Permission,
    PermissionId, PermissionKind, PermissionOption, Rejection,
};
use std::collections::BTreeMap;

/// The connection and command each waiting commit answers.
pub(super) type Commits = BTreeMap<PermissionId, (ConnId, CommandId)>;

impl<R: FnMut(Update)> Session<R> {
    /// Puts a commit before the person as a permission request.
    pub(super) fn ask_commit(
        &mut self,
        conn: ConnId,
        id: CommandId,
        ask: &CommitAsk,
    ) -> Result<(), Rejection> {
        let commits = &mut self.guests.commits;
        // A resend while it waits: the outcome goes to the newer connection.
        if let Some(waiting) = commits.values_mut().find(|(_, asked)| *asked == id) {
            waiting.0 = conn;
            return Ok(());
        }
        if commits.len() >= MAX_COMMITS_WAITING {
            return Err(Rejection::QueueFull);
        }
        self.next_permission += 1;
        let permission = PermissionId(self.next_permission);
        self.guests.commits.insert(permission, (conn, id));
        let option = |id: &str, kind, name: &str| PermissionOption {
            id: id.to_owned(),
            kind,
            name: name.to_owned(),
        };
        self.emit(Change::PermissionAsked {
            permission: Permission {
                call_id: None,
                id: permission,
                options: vec![
                    option(COMMIT_SIGN, PermissionKind::AllowOnce, "Sign"),
                    option(COMMIT_DENY, PermissionKind::RejectOnce, "Deny"),
                ],
                question: None,
                guest: None,
                title: ask.title(),
            },
        });
        Ok(())
    }

    /// The person's answer to a waiting commit; `None` when `permission` is
    /// not one.
    pub(super) fn answer_commit(
        &mut self,
        permission: PermissionId,
        option: &str,
    ) -> Option<Result<(), Rejection>> {
        if !self.guests.commits.contains_key(&permission) {
            return None;
        }
        let rejected = match option {
            COMMIT_SIGN => None,
            COMMIT_DENY => Some(Rejection::Denied),
            _ => return Some(Err(Rejection::UnknownOption)),
        };
        self.end_commit(permission, rejected);
        Some(Ok(()))
    }

    /// Withdraws the commits `ended` picks: nobody is there to sign them.
    pub(super) fn drop_commits(&mut self, ended: impl Fn(ConnId) -> bool) {
        let commits = self.guests.commits.iter();
        let gone: Vec<_> = commits
            .filter(|(_, (conn, _))| ended(*conn))
            .map(|(permission, _)| *permission)
            .collect();
        for permission in gone {
            self.end_commit(permission, Some(Rejection::NotReady));
        }
    }

    fn end_commit(&mut self, permission: PermissionId, rejected: Option<Rejection>) {
        if let Some((conn, id)) = self.guests.commits.remove(&permission) {
            self.emit(Change::PermissionResolved { id: permission });
            self.ack(conn, id, rejected);
        }
    }
}
