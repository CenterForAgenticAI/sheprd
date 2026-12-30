//! The role the person has the agent act in.

use sheprd_chat_protocol::{OptionValue, Role, RoleBrief, RoleColor, RoleIcon, Setting, Settings};

use super::*;

pub(super) fn auditor() -> RoleBrief {
    RoleBrief {
        role: Role {
            id: "auditor".into(),
            name: "Auditor".into(),
            icon: RoleIcon::Shield,
            color: RoleColor::Teal,
        },
        instructions: "Look for holes.".into(),
        ..RoleBrief::default()
    }
}

fn set(harness: &mut Harness, role: Option<RoleBrief>) {
    harness.command(
        0,
        Command::SetRole {
            role: role.map(Box::new),
        },
    );
}

/// The note the latest prompt went out with.
fn last_note(harness: &Harness) -> String {
    let notes = harness.transcript().entries.iter().rev();
    let mut notes = notes.filter_map(|entry| match &entry.kind {
        EntryKind::User { note, .. } => Some(note.clone().unwrap_or_default()),
        _ => None,
    });
    notes.next().unwrap()
}

fn current(harness: &Harness) -> Option<&str> {
    let role = harness.transcript().roles.as_ref()?.current()?;
    Some(role.name.as_str())
}

#[test]
fn a_role_shows_at_once_and_goes_with_the_next_prompt_only() {
    let mut harness = ready();
    assert_eq!(
        harness.transcript().roles,
        Some(sheprd_chat_protocol::Roles::default())
    );
    set(&mut harness, Some(auditor()));
    assert_eq!(current(&harness), Some("Auditor"));
    let id = prompt(&mut harness, 0, "check this");
    assert!(last_note(&harness).contains("Look for holes."));
    harness.respond(id, json!({"stopReason": "end_turn"}));
    prompt(&mut harness, 0, "and this");
    assert!(!last_note(&harness).contains("Look for holes."));
}

#[test]
fn a_role_with_markup_in_its_name_is_refused() {
    let mut harness = ready();
    let mut role = auditor();
    role.role.name = "<b>".into();
    set(&mut harness, Some(role));
    assert_eq!(current(&harness), None);
}

#[test]
fn a_role_switches_to_the_first_mode_the_agent_offers() {
    let mut harness = ready();
    let mut role = auditor();
    role.modes = vec!["read-only".into(), "plan".into(), "default".into()];
    set(&mut harness, Some(role));
    let request = harness.last_request("session/set_mode");
    assert_eq!(request["params"]["modeId"], "plan");
}

#[test]
fn a_roles_model_is_not_the_persons_pick_for_their_next_chat() {
    let options = |model: &str| {
        json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": model, "options": [
                {"value": "opus", "name": "Opus 5.6"}, {"value": "f52", "name": "Fable 5.2"}]}])
    };
    let root = tempfile::tempdir().unwrap();
    let own = Settings {
        agent: "claude".into(),
        options: vec![Setting {
            id: "model".into(),
            value: OptionValue::Choice { id: "opus".into() },
        }],
        ..Settings::default()
    };
    crate::known::save_picked(root.path(), Agent::Claude, &own).unwrap();
    let mut harness = harness_with(config());
    harness.session.keep_picks(root.path().to_owned());
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let id = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"sessionId": "s1", "configOptions": options("opus")}),
    );

    let mut role = auditor();
    role.model = Some("fable".into());
    set(&mut harness, Some(role));
    let request = harness.last_request("session/set_config_option");
    assert_eq!(request["params"]["value"], "f52");
    harness.respond(
        request["id"].as_i64().unwrap(),
        json!({"configOptions": options("f52")}),
    );
    assert_eq!(crate::known::picked(root.path(), Agent::Claude), Some(own));
    for model in ["opus", "f52"] {
        harness.command(
            0,
            Command::SetOption {
                id: "model".into(),
                value: OptionValue::Choice { id: model.into() },
            },
        );
        let request = harness.last_request("session/set_config_option");
        harness.respond(
            request["id"].as_i64().unwrap(),
            json!({"configOptions": options(model)}),
        );
        let picked = crate::known::picked(root.path(), Agent::Claude).unwrap();
        assert_eq!(
            picked.options[0].value,
            OptionValue::Choice { id: model.into() }
        );
    }
}

#[test]
fn a_continued_chat_shows_the_role_its_notes_tell_of() {
    let mut harness = ready();
    set(&mut harness, Some(auditor()));
    prompt(&mut harness, 0, "check this");
    let mut history = Transcript::new("Claude");
    history.entries = harness.transcript().entries.clone();
    let harness = harness_with(Config {
        history: Some(history),
        ..config()
    });
    assert_eq!(current(&harness), Some("Auditor"));
}

#[test]
fn a_role_restored_only_from_a_checkpoint_survives_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = checkpoint::started(dir.path(), false);
    let id = first.last_request("session/new")["id"].as_i64().unwrap();
    first.respond(id, json!({"sessionId":"s1"}));
    set(&mut first, Some(auditor()));
    let turn = prompt(&mut first, 0, "before reboot");
    first.agent_says("saved answer");
    first.respond(turn, json!({"stopReason":"end_turn"}));
    drop(first);

    let mut resumed = checkpoint::started(dir.path(), true);
    let id = resumed.last_request("session/load")["id"].as_i64().unwrap();
    resumed.respond(id, json!({}));
    assert_eq!(current(&resumed), Some("Auditor"));
    resumed.session.context.compacted();
    prompt(&mut resumed, 0, "after compaction");
    assert!(last_note(&resumed).contains("Look for holes."));
}

#[test]
fn a_checkpoint_keeps_the_role_of_a_dropped_prompt_until_a_later_clear() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = checkpoint::started(dir.path(), false);
    let id = first.last_request("session/new")["id"].as_i64().unwrap();
    first.respond(id, json!({"sessionId":"s1"}));
    set(&mut first, Some(auditor()));
    let turn = prompt(&mut first, 0, "check this");
    first.agent_says("checked");
    let reply = first.transcript().last_entry_id().unwrap();
    first.respond(turn, json!({"stopReason":"end_turn"}));
    first.session.emit(Change::Truncate { before: reply });
    first.session.save_history(true);
    drop(first);

    let mut resumed = checkpoint::started(dir.path(), true);
    let id = resumed.last_request("session/load")["id"].as_i64().unwrap();
    resumed.respond(id, json!({}));
    assert_eq!(current(&resumed), Some("Auditor"));
    resumed.session.context.compacted();
    let turn = prompt(&mut resumed, 0, "continue");
    assert!(last_note(&resumed).contains("Look for holes."));
    resumed.respond(turn, json!({"stopReason":"end_turn"}));
    set(&mut resumed, None);
    let turn = prompt(&mut resumed, 0, "done");
    resumed.respond(turn, json!({"stopReason":"end_turn"}));
    drop(resumed);

    let mut cleared = checkpoint::started(dir.path(), true);
    let id = cleared.last_request("session/load")["id"].as_i64().unwrap();
    cleared.respond(id, json!({}));
    let t = cleared.transcript();
    let reply = t
        .entries
        .iter()
        .find(|e| e.kind.text() == Some("checked"))
        .unwrap();
    assert_eq!(
        t.roles.as_ref().unwrap().at(reply.id),
        Some(&auditor().role)
    );
    assert_eq!(current(&cleared), None);
}

#[test]
fn a_resumed_threads_role_boundaries_use_the_reassigned_ids() {
    let dir = tempfile::tempdir().unwrap();
    let id = sheprd_chat_protocol::thread::ThreadId::random();
    let mut first = kept::kept_with(dir.path(), id, None, None);
    let turn = prompt(&mut first, 1, "first");
    first.agent_says("first answer");
    first.respond(turn, json!({"stopReason":"end_turn"}));
    set(&mut first, Some(auditor()));
    let turn = prompt(&mut first, 1, "second");
    first.respond(turn, json!({"stopReason":"end_turn"}));
    let history = first.transcript().clone();
    let last = history.last_entry_id();
    drop(first);
    let resumed = harness_with(Config {
        history: Some(history),
        thread: Some(kept::reopen(dir.path(), id)),
        load: Some("s1".into()),
        cwd: kept::work(),
        ..config()
    });
    let t = resumed.transcript();
    let roles = t.roles.as_ref().unwrap();
    let mut prompts = t
        .entries
        .iter()
        .filter(|e| matches!(e.kind, EntryKind::User { .. }));
    let first = prompts.next().unwrap().id;
    assert!(Some(first) > last);
    assert_eq!(roles.at(first), None);
    assert_eq!(roles.at(prompts.next().unwrap().id), Some(&auditor().role));
}

#[test]
fn a_guest_prompt_does_not_start_a_pending_role() {
    let mut h = ready();
    set(&mut h, Some(auditor()));
    let _owner = h.subscribe(0, false, None);
    let _relay = h.subscribe(1, false, None);
    h.command(
        1,
        Command::GuestPrompt {
            guest: sheprd_chat_protocol::Guest::new("Bob", "tma"),
            text: "guest".into(),
        },
    );
    let permission = h.transcript().permissions.last().unwrap().id;
    h.command(
        0,
        Command::Answer {
            permission,
            option: sheprd_chat_protocol::GUEST_ALLOW.to_owned(),
        },
    );
    let guest = h.transcript().last_entry_id().unwrap();
    assert_eq!(current(&h), Some("Auditor"));
    assert!(!last_note(&h).contains("Look for holes."));
    let turn = h.last_request("session/prompt")["id"].as_i64().unwrap();
    h.agent_says("guest reply");
    h.respond(turn, json!({"stopReason":"end_turn"}));
    prompt(&mut h, 0, "owner");
    let t = h.transcript();
    let roles = t.roles.as_ref().unwrap();
    assert_eq!(roles.at(guest), None);
    assert_eq!(roles.at(t.last_entry_id().unwrap()), Some(&auditor().role));
    assert!(last_note(&h).contains("Look for holes."));
}

#[test]
fn dropping_the_owner_prompt_does_not_make_an_active_role_pending_again() {
    for guest in [false, true] {
        let mut h = ready();
        set(&mut h, Some(auditor()));
        let turn = prompt(&mut h, 0, "review this");
        h.agent_says("reviewed");
        let reply = h.transcript().last_entry_id().unwrap();
        h.respond(turn, json!({"stopReason":"end_turn"}));
        h.session.emit(Change::Truncate { before: reply });
        assert_eq!(h.transcript().entries[0].id, reply);

        if guest {
            h.session.show_prompt(
                "guest",
                0,
                None,
                vec![],
                Some(sheprd_chat_protocol::Guest::new("Bob", "tma")),
                role::PromptRole::Skip,
            );
        } else {
            set(&mut h, None);
        }
        let roles = h.transcript().roles.as_ref().unwrap();
        assert_eq!(roles.at(reply), Some(&auditor().role));
    }
}

#[test]
fn a_prepared_prompt_sent_as_the_next_turn_keeps_its_role_after_a_clear() {
    let mut h = ready();
    set(&mut h, Some(auditor()));
    let first = prompt(&mut h, 0, "start");
    let prepared = h.session.outgoing("follow up", &[], None, false).unwrap();
    set(&mut h, None);
    h.respond(first, json!({"stopReason":"end_turn"}));
    h.session.send_outgoing(prepared);
    let delayed = h.transcript().last_entry_id().unwrap();
    let roles = h.transcript().roles.as_ref().unwrap();
    assert_eq!(roles.at(delayed), Some(&auditor().role));
    assert_eq!(roles.current(), None);
    assert!(h.session.picks.role_pending);
}

#[test]
fn a_delayed_role_edit_cannot_reactivate_a_role_ended_elsewhere() {
    let mut h = ready();
    set(&mut h, Some(auditor()));
    let mut edited = auditor();
    edited.instructions = "New instructions".into();
    let update = Command::UpdateRole {
        role: Box::new(edited),
    };
    h.command(0, update.clone());
    prompt(&mut h, 0, "owner");
    assert!(last_note(&h).contains("New instructions"));
    set(&mut h, None);
    h.command(0, update);
    assert_eq!(current(&h), None);
}

#[test]
fn a_role_picked_before_startup_applies_before_the_first_prompt() {
    check_startup_role(config());
}

#[test]
fn a_custom_agent_applies_the_startup_role_but_skips_inherited_settings() {
    check_startup_role(Config {
        agent: "Custom".into(),
        harness: None,
        login_hint: None,
        settings: Some(Settings {
            agent: "claude".into(),
            auto_accept: true,
            ..Settings::default()
        }),
        ..config()
    });
}

fn check_startup_role(config: Config) {
    let mut h = harness_with(config);
    h.session.start();
    let mut role = auditor();
    role.model = Some("sonnet".into());
    role.modes = vec!["missing".into(), "plan".into()];
    set(&mut h, Some(role));
    h.command(
        0,
        Command::Prompt {
            text: "review".into(),
            attachments: vec![],
            origin: None,
        },
    );
    let initialize = h.last_request("initialize");
    h.respond(
        initialize["id"].as_i64().unwrap(),
        json!({"protocolVersion":1, "agentCapabilities":{}}),
    );
    let new = h.last_request("session/new");
    let options = |current: &str| {
        json!([{"id":"model","name":"Model","category":"model","type":"select",
        "currentValue":current,"options":[{"value":"opus","name":"Opus"},{"value":"s","name":"Sonnet"}]}])
    };
    h.respond(new["id"].as_i64().unwrap(), json!({"sessionId":"s1","configOptions": options("opus"),
        "modes":{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]}}));
    let model = h.last_request("session/set_config_option");
    assert_eq!(model["params"]["value"], "s");
    assert_eq!(h.transcript().queued.len(), 1);
    h.respond(
        model["id"].as_i64().unwrap(),
        json!({"configOptions":options("s")}),
    );
    let mode = h.last_request("session/set_mode");
    assert_eq!(mode["params"]["modeId"], "plan");
    assert_eq!(h.transcript().queued.len(), 1);
    h.respond(mode["id"].as_i64().unwrap(), json!({}));
    assert!(h.transcript().queued.is_empty());
    assert!(!h.transcript().auto_accept);
    assert!(last_note(&h).contains("Look for holes."));
}

#[test]
fn a_prompt_waits_for_the_latest_role_mode_even_when_it_looked_current() {
    let mut h = ready();
    let mut role = auditor();
    role.modes = vec!["plan".into()];
    set(&mut h, Some(role.clone()));
    let first = h.last_request("session/set_mode");
    role.modes = vec!["default".into()];
    set(&mut h, Some(role));
    h.command(
        0,
        Command::Prompt {
            text: "check".into(),
            attachments: vec![],
            origin: None,
        },
    );
    assert!(h.sent().is_empty());
    assert_eq!(h.transcript().queued.len(), 1);
    h.respond(first["id"].as_i64().unwrap(), json!({}));
    let second = h.last_request("session/set_mode");
    assert_eq!(second["params"]["modeId"], "default");
    assert_eq!(h.transcript().queued.len(), 1);
    h.respond(second["id"].as_i64().unwrap(), json!({}));
    h.last_request("session/prompt");
    assert_eq!(h.transcript().modes.as_ref().unwrap().current, "default");
    assert!(h.transcript().queued.is_empty());
}

#[test]
fn a_role_edit_keeps_the_persons_mode_and_an_active_turn() {
    let mut h = ready();
    let turn = prompt(&mut h, 0, "start");
    let mut role = auditor();
    role.modes = vec!["plan".into()];
    set(&mut h, Some(role.clone()));
    let request = h.last_request("session/set_mode");
    h.respond(request["id"].as_i64().unwrap(), json!({}));
    assert_eq!(h.transcript().status, Status::Working);
    h.respond(turn, json!({"stopReason":"end_turn"}));
    h.command(
        0,
        Command::SetMode {
            id: "default".into(),
        },
    );
    let request = h.last_request("session/set_mode");
    h.respond(request["id"].as_i64().unwrap(), json!({}));
    role.instructions = "Check the docs.".into();
    role.role.color = RoleColor::Blue;
    h.command(
        0,
        Command::UpdateRole {
            role: Box::new(role),
        },
    );
    assert!(h.sent().is_empty());
    assert_eq!(
        h.transcript()
            .roles
            .as_ref()
            .unwrap()
            .current()
            .unwrap()
            .color,
        RoleColor::Blue
    );
    prompt(&mut h, 0, "review");
    assert!(last_note(&h).contains("Check the docs."));
}

#[test]
fn a_pick_or_clear_while_loading_follows_the_restored_roles() {
    for clear in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut first = checkpoint::started(dir.path(), false);
        let id = first.last_request("session/new")["id"].as_i64().unwrap();
        first.respond(id, json!({"sessionId":"s1"}));
        set(&mut first, Some(auditor()));
        let turn = prompt(&mut first, 0, "before");
        first.agent_says("historical reply");
        first.respond(turn, json!({"stopReason":"end_turn"}));
        drop(first);

        let mut h = checkpoint::started(dir.path(), true);
        let id = h.last_request("session/load")["id"].as_i64().unwrap();
        let mut next = auditor();
        next.role.id = "editor".into();
        next.role.name = "Editor".into();
        next.instructions = "Edit the docs.".into();
        set(&mut h, (!clear).then_some(next.clone()));
        h.respond(id, json!({}));
        let old = h
            .transcript()
            .entries
            .iter()
            .find(|e| e.kind.text() == Some("historical reply"))
            .unwrap()
            .id;
        assert!(h.session.picks.role_pending);
        prompt(&mut h, 0, "after");
        let roles = h.transcript().roles.as_ref().unwrap();
        assert_eq!(roles.at(old), Some(&auditor().role));
        assert_eq!(
            roles.at(h.transcript().last_entry_id().unwrap()),
            (!clear).then_some(&next.role)
        );
        assert!(last_note(&h).contains(if clear {
            "ended your role"
        } else {
            "Edit the docs."
        }));
    }
}

#[test]
fn a_new_pick_supersedes_the_mode_waiting_for_a_roles_model() {
    for manual in [false, true] {
        let mut h = ready();
        let models = |model: &str| {
            json!([{
                "id":"model","name":"Model","category":"model","type":"select",
                "currentValue":model,"options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]
            }])
        };
        h.update(json!({"sessionUpdate":"config_option_update","configOptions":models("a")}));
        let mut role = auditor();
        role.model = Some("b".into());
        role.modes = vec!["plan".into()];
        set(&mut h, Some(role));
        let sent = h.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["method"], "session/set_config_option");
        if manual {
            h.command(
                0,
                Command::SetMode {
                    id: "default".into(),
                },
            );
        } else {
            set(&mut h, None);
        }
        assert!(h.sent().is_empty());
        h.respond(
            sent[0]["id"].as_i64().unwrap(),
            json!({"configOptions":models("b")}),
        );
        assert!(h.sent().is_empty());
        assert!(!h.session.carrying());
        assert_eq!(h.transcript().modes.as_ref().unwrap().current, "default");
    }
}

#[test]
fn a_permission_config_option_is_reconciled_after_a_delayed_reply() {
    let mut h = ready();
    let options = |current: &str| {
        json!([{
            "id":"access","name":"Access","category":"mode","type":"select",
            "currentValue":current,"options":[{"value":"full","name":"Full"},{"value":"read","name":"Read"}]
        }])
    };
    h.update(json!({"sessionUpdate":"config_option_update","configOptions":options("read")}));
    let mut role = auditor();
    role.modes = vec!["full".into()];
    set(&mut h, Some(role.clone()));
    let first = h.last_request("session/set_config_option");
    assert_eq!(first["params"]["value"], "full");
    role.modes = vec!["read".into()];
    set(&mut h, Some(role));
    assert!(h.sent().is_empty());
    h.respond(
        first["id"].as_i64().unwrap(),
        json!({"configOptions":options("full")}),
    );
    let second = h.last_request("session/set_config_option");
    assert_eq!(second["params"]["value"], "read");
    h.respond(
        second["id"].as_i64().unwrap(),
        json!({"configOptions":options("read")}),
    );
    assert!(!h.session.carrying());
}
