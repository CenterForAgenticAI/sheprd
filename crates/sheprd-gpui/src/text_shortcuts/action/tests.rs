use super::*;

fn chat(agent: Option<Agent>, model: Option<&str>, prompt: Option<&str>) -> NewChat {
    NewChat {
        agent,
        model: model.map(str::to_owned),
        prompt: prompt.map(str::to_owned),
        muted: false,
    }
}

#[test]
fn words_are_sent_and_a_command_runs() {
    assert_eq!(Action::of("Please continue"), Action::Send);
    assert_eq!(Action::of("$HOME is wrong, fix it"), Action::Send);
    assert_eq!(Action::of("$ "), Action::Send);
    // A pasted session of several lines is a prompt, not a command.
    assert_eq!(Action::of("$ cargo test\nfails, why?"), Action::Send);
    assert_eq!(
        Action::of("  $ just test | tail -5 \n"),
        Action::Run("just test | tail -5".into())
    );
}

#[test]
fn a_command_with_hidden_characters_is_refused() {
    for text in [
        "$ just\u{200b} test",
        "$ sheprd chat new --prompt 'Go\u{202e} on'",
        "$ sheprd chat new --prompt 'Go\non\u{200b}'",
    ] {
        assert_eq!(Action::of(text), Action::Refused, "{text:?}");
    }
    // Nothing runs from these, so the agent is sent them like any words.
    for text in ["Go\u{200b} on", "$ cargo test\r\nfails\u{200b}, why?"] {
        assert_eq!(Action::of(text), Action::Send, "{text:?}");
    }
}

#[test]
fn chat_new_starts_a_chat_with_its_agent_model_and_prompt() {
    assert_eq!(
        Action::of("$ sheprd chat new claude --model sonnet --prompt 'Review it'"),
        Action::Chat(chat(Some(Agent::Claude), Some("sonnet"), Some("Review it")))
    );
    assert_eq!(
        Action::of("$ sheprd chat new"),
        Action::Chat(chat(None, None, None))
    );
    assert_eq!(
        Action::of(r#"$ sheprd chat new --prompt "Say \"hi\" (it's ok)""#),
        Action::Chat(chat(None, None, Some("Say \"hi\" (it's ok)")))
    );
}

#[test]
fn what_only_a_shell_or_the_command_can_do_runs_as_a_command() {
    for line in [
        "sheprd chat new claude && echo done",
        "sheprd chat new --prompt \"$TASK\"",
        "sheprd chat new --prompt-file brief.md",
        "sheprd chat new --pane w1:p2",
        "sheprd --window 3 chat new",
        "sheprd chat new --new-space Review",
        "sheprd chat new nosuchagent",
        "sheprd chat status",
        "echo sheprd chat new",
    ] {
        assert_eq!(
            Action::of(&format!("$ {line}")),
            Action::Run(line.into()),
            "{line}"
        );
    }
}

#[test]
fn an_action_reads_back_from_its_text() {
    for action in [
        Action::Run("gh pr view --web".into()),
        Action::Chat(chat(None, None, None)),
        Action::Chat(chat(
            Some(Agent::Codex),
            Some("Sonnet 5.6"),
            Some("Read ~/a.md; it's\n$HOME `here`"),
        )),
        Action::Chat(NewChat {
            muted: true,
            ..chat(None, Some("opus"), Some("Go"))
        }),
    ] {
        assert_eq!(Action::of(&action.text().unwrap()), action);
    }
}

#[test]
fn the_starter_review_shortcuts_start_a_chat() {
    let list = sheprd_remote_control::control::shortcuts::default_shortcuts();
    for (id, file) in [
        ("sheprd-default-review-agent", " review.md "),
        ("sheprd-default-security-review", " security-review.md "),
    ] {
        let shortcut = list.iter().find(|shortcut| shortcut.id == id).unwrap();
        let Action::Chat(chat) = Action::of(&shortcut.text) else {
            panic!("{id} starts no chat");
        };
        assert_eq!((chat.agent, chat.model), (None, None));
        assert!(chat.prompt.unwrap().contains(file));
    }
}

#[test]
fn chat_once_has_another_agent_answer_the_prompt() {
    let once = |agent, model: Option<&str>, context| {
        Action::Once(OncePrompt {
            once: Once {
                agent,
                model: model.map(str::to_owned),
                context,
            },
            prompt: "Update it's\nchangelog".to_owned(),
        })
    };
    let short = once(Some(Agent::Claude), Some("sonnet"), OnceContext::Short);
    assert_eq!(
        Action::of(
            "$ sheprd chat once claude --model sonnet --prompt 'Update it'\\''s\nchangelog'"
        ),
        short
    );
    for action in [
        short,
        once(None, Some("Sonnet 5.6"), OnceContext::Prompt),
        once(Some(Agent::Codex), None, OnceContext::Full),
    ] {
        assert_eq!(Action::of(&action.text().unwrap()), action);
    }
    // Neither says who answers, or says it in a way Sheprd can read.
    for line in [
        "sheprd chat once --prompt Go",
        "sheprd chat once claude",
        "sheprd chat once claude --context some --prompt Go",
        "sheprd chat once claude --prompt-file brief.md",
    ] {
        assert_eq!(Action::of(&format!("$ {line}")), Action::Run(line.into()));
    }
    assert_eq!(
        Action::of("$ sheprd chat once claude --prompt 'Go\u{202e} on'"),
        Action::Refused
    );
}
