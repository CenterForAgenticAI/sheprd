use super::*;
use sheprd_chat_protocol::{Entry, EntryId};

const ASK: &str = "I need a key.\n\n:::secret Provide the test key\nkey: API_KEY\ndest: env-file:.env.local\nRun webhook tests\n:::\n";

fn agent(text: &str) -> EntryKind {
    EntryKind::Agent { text: text.into() }
}

fn user(text: &str) -> EntryKind {
    EntryKind::User {
        guest: None,
        text: text.into(),
        files: 0,
        note: None,
    }
}

fn transcript(entries: Vec<EntryKind>) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = (1..)
        .zip(entries)
        .map(|(id, kind)| Entry {
            id: EntryId(id),
            kind,
        })
        .collect();
    transcript
}

#[test]
fn a_block_is_read_with_its_headers_and_reason() {
    let blocks = blocks(ASK);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].title, "Provide the test key");
    assert_eq!(blocks[0].key, "API_KEY");
    assert_eq!(blocks[0].dest, "env-file:.env.local");
    assert_eq!(blocks[0].reason, "Run webhook tests");
}

#[test]
fn only_whole_valid_blocks_outside_code_ask() {
    for text in [
        // Still being written.
        ":::secret\nkey: K\ndest: env",
        "```\n:::secret\nkey: K\ndest: env\n:::\n```",
        "    :::secret\nkey: K\ndest: env\n:::",
        ":::secretive\nkey: K\ndest: env\n:::",
        ":::secret\nkey: BAD KEY\ndest: env\n:::",
        ":::secret\nkey: K\ndest: env-file:../outside\n:::",
        ":::secret\ndest: env\n:::",
    ] {
        assert_eq!(blocks(text), Vec::new(), "{text}");
    }
    assert_eq!(
        blocks(":::secret\nkey: K\ndest: env\n:::")[0].title,
        "Provide K"
    );
}

#[test]
fn a_receipt_for_the_same_key_and_place_answers_a_request() {
    let receipt = "Injected API_KEY (9 bytes) into .env.local (mode 0600; redacted from chat)";
    assert_eq!(open(&transcript(vec![agent(ASK)])).len(), 1);
    assert_eq!(open(&transcript(vec![agent(ASK), user("go on")])).len(), 1);
    assert_eq!(open(&transcript(vec![agent(ASK), user(receipt)])), []);
    // Another file's receipt answers nothing here, nor does one the agent
    // writes itself.
    let other = receipt.replace(".env.local", ".env");
    assert_eq!(open(&transcript(vec![agent(ASK), user(&other)])).len(), 1);
    assert_eq!(open(&transcript(vec![agent(ASK), agent(receipt)])).len(), 1);

    // Asked again later, it waits again, as a request of its own.
    let again = open(&transcript(vec![agent(ASK), user(receipt), agent(ASK)]));
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].entry, 3);
    assert_ne!(id(&["p1"], 1, 0), id(&["p1"], again[0].entry, 0));
}

#[test]
fn asking_twice_before_an_answer_keeps_the_latest() {
    let open = open(&transcript(vec![agent(ASK), agent(ASK)]));
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].entry, 2);
}

#[test]
fn a_viewers_transcript_asks_nothing() {
    let mut viewed = transcript(vec![agent(ASK)]);
    viewed.read_only = true;
    assert_eq!(open(&viewed), []);
}
