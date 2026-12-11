use super::super::prompt;
use sheprd_chat_protocol::naming::{SPACE_PROMPT, SPACE_PROMPT_FILE};

#[test]
fn missing_or_empty_space_prompt_falls_back_to_built_in() {
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("sheprd/chat-prompts");
    assert_eq!(prompt::load_from(&prompts), SPACE_PROMPT);
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(prompts.join(SPACE_PROMPT_FILE), "   \n\t  ").unwrap();
    assert_eq!(prompt::load_from(&prompts), SPACE_PROMPT);
}

#[test]
fn custom_space_prompt_overrides_built_in_and_migrates_from_legacy_herdr_dir() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("herdr/chat-prompts");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(
        legacy.join(SPACE_PROMPT_FILE),
        "  Give a 4-word name: {{ context }}  \n",
    )
    .unwrap();
    let prompts = dir.path().join("sheprd/chat-prompts");
    assert_eq!(
        prompt::load_from(&prompts),
        "Give a 4-word name: {{ context }}"
    );
    assert!(prompts.join(SPACE_PROMPT_FILE).is_file());
}

#[test]
fn oversized_or_non_utf8_space_prompt_falls_back_to_built_in() {
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("sheprd/chat-prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    let path = prompts.join(SPACE_PROMPT_FILE);
    std::fs::write(&path, "x".repeat(prompt::MAX_FILE as usize + 1)).unwrap();
    assert_eq!(prompt::load_from(&prompts), SPACE_PROMPT);
    std::fs::write(&path, [0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(prompt::load_from(&prompts), SPACE_PROMPT);
}
