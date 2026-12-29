//! The role the person has the agent act in.

use sheprd_chat_protocol::{OptionValue, Role, RoleBrief, RoleColor, RoleIcon, Setting, Settings};

use super::*;

fn auditor() -> RoleBrief {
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
