#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

mod action_button;
mod activities;
mod agents;
mod assist;
mod auto_accept;
mod automatic;
mod briefs;
mod change;
mod delta;
mod directive;
mod disk_watch;
mod display;
mod drafts;
mod endpoint;
mod excerpt;
mod frame;
mod guests;
mod harnesses;
mod lazy_media;
mod load_watch;
mod media;
mod naming;
mod next_step;
mod notices;
mod nudge;
mod origin;
mod pull_author;
mod pull_requests;
mod questions;
mod rail;
mod revisions;
mod roles;
mod run_step;
mod sent_notes;
mod settings;
mod shortcut_hints;
mod standing;
mod switch;
mod threads;
mod watch;
mod wire;
mod worktree_rail;
mod worktree_reviews;

fn text(id: u64, kind: fn(String) -> EntryKind, value: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: kind(value.to_owned()),
    }
}

fn agent(id: u64, value: &str) -> Entry {
    text(id, |text| EntryKind::Agent { text }, value)
}

fn user(id: u64, value: &str) -> Entry {
    text(
        id,
        |text| EntryKind::User {
            guest: None,
            text,
            files: 0,
            note: None,
        },
        value,
    )
}

fn tool(id: u64, status: ToolStatus) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: "call-1".to_owned(),
            content: Vec::new(),
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status,
            title: "cargo test".to_owned(),
        }),
    }
}

fn permission(id: u64) -> Permission {
    Permission {
        guest: None,
        call_id: Some("call-1".to_owned()),
        id: PermissionId(id),
        options: vec![PermissionOption {
            id: "allow".to_owned(),
            kind: PermissionKind::AllowOnce,
            name: "Allow".to_owned(),
        }],
        question: None,
        title: "Run cargo test?".to_owned(),
    }
}
