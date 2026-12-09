use crate::directive::{
    Bubble, Directive, Interaction, MAX_BUBBLES, Opening, Screen, bubble_end, closes, line,
};
use serde_json::{Value, json};

/// The cases every client runs, Swift and Kotlin too.
fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/chat_directives.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A directive as the fixture writes it.
fn written(directive: Option<Directive<'_>>) -> Value {
    match directive {
        None => Value::Null,
        Some(Directive::Close) => json!({ "kind": "close" }),
        Some(Directive::Screen(effect)) => json!({ "kind": "screen", "name": effect.name() }),
        Some(Directive::Cue(name)) => json!({ "kind": "cue", "name": name }),
        Some(Directive::Interaction { kind, title }) => {
            json!({ "kind": "interaction", "name": kind.name(), "title": title })
        }
        Some(Directive::Bubble(Opening {
            effect,
            text,
            closed,
        })) => json!({
            "kind": "bubble", "name": effect.name(), "text": text, "closed": closed
        }),
    }
}

#[test]
fn every_line_reads_as_the_shared_cases_say() {
    let fixture = fixture();
    let cases = fixture["lines"].as_array().unwrap();
    assert!(cases.len() > 20);
    for case in cases {
        let text = case["line"].as_str().unwrap();
        assert_eq!(written(line(text)), case["directive"], "{text:?}");
    }
}

#[test]
fn every_bubble_ends_where_the_shared_cases_say() {
    let fixture = fixture();
    for case in fixture["bubble_ends"].as_array().unwrap() {
        let text = case["line"].as_str().unwrap();
        let end = bubble_end(text).map_or(Value::Null, |end| json!(end));
        assert_eq!(end, case["end"], "{text:?}");
    }
}

#[test]
fn each_name_reads_back_as_itself() {
    for effect in Bubble::ALL {
        let written = format!(":::{}", effect.name());
        assert!(
            matches!(line(&written), Some(Directive::Bubble(Opening { effect: found, .. })) if found == *effect)
        );
    }
    for effect in Screen::ALL {
        assert_eq!(
            line(&format!("::{}", effect.name())),
            Some(Directive::Screen(*effect))
        );
    }
    for kind in Interaction::ALL {
        assert_eq!(
            line(&format!(":::{} Title", kind.name())),
            Some(Directive::Interaction {
                kind: *kind,
                title: "Title"
            })
        );
    }
}

#[test]
fn an_interaction_block_ends_only_at_a_bare_close() {
    assert!(closes(":::"));
    assert!(closes("  :::  "));
    assert!(!closes("done :::"));
    assert_eq!(MAX_BUBBLES, 8);
}
