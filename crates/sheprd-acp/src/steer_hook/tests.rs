#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{ffi::OsString, path::Path};

use acp::v1 as wire;
use serde_json::{Value, json};
use sheprd_chat_protocol::{Agent, EndpointId, encode_frame};

use super::*;
use crate::cli::{Error as CliError, Parsed};

fn no_env(_: &str) -> Option<OsString> {
    None
}

#[test]
fn cli_parses_steer_pop_and_steer_install_options() {
    let id = EndpointId::random();
    let parsed = parse_pop(
        [
            "--format",
            "antigravity",
            "--endpoint",
            id.as_str(),
            "--session-id",
            "conv-42",
        ]
        .into_iter()
        .map(OsString::from),
    )
    .unwrap();
    assert_eq!(
        parsed,
        Parsed::SteerPop(PopOptions {
            endpoint: Some(id),
            format: Format::Antigravity,
            session_id: Some("conv-42".to_owned()),
        })
    );

    assert_eq!(
        parse_pop(std::iter::empty()).unwrap(),
        Parsed::SteerPop(PopOptions {
            endpoint: None,
            format: Format::Plain,
            session_id: None,
        })
    );

    assert_eq!(
        parse_pop(["--format", "bogus"].into_iter().map(OsString::from)),
        Err(CliError::InvalidSteerFormat("bogus".to_owned()))
    );

    let installed = parse_install(["antigravity"].into_iter().map(OsString::from)).unwrap();
    assert_eq!(
        installed,
        Parsed::SteerInstall(InstallOptions {
            target: Target::Antigravity,
            uninstall: false,
        })
    );

    let removed = parse_install(["--uninstall", "gemini"].into_iter().map(OsString::from)).unwrap();
    assert_eq!(
        removed,
        Parsed::SteerInstall(InstallOptions {
            target: Target::Gemini,
            uninstall: true,
        })
    );

    assert_eq!(
        parse_install(["unknown"].into_iter().map(OsString::from)),
        Err(CliError::InvalidSteerTarget("unknown".to_owned()))
    );
}

#[test]
fn format_output_matches_each_harness_contract() {
    assert_eq!(format_output(Format::Plain, None, &[]), "");
    assert_eq!(
        format_output(Format::Plain, None, &["a".into(), "b".into()]),
        "a\n\nb\n"
    );

    assert_eq!(
        format_output(Format::Antigravity, Some("PreInvocation"), &[]),
        "{}\n"
    );
    let pre: Value = serde_json::from_str(&format_output(
        Format::Antigravity,
        Some("PreInvocation"),
        &["also check docs".into()],
    ))
    .unwrap();
    assert_eq!(
        pre,
        json!({"injectSteps": [{"userMessage": "also check docs"}]})
    );

    let post: Value = serde_json::from_str(&format_output(
        Format::Antigravity,
        Some("PostInvocation"),
        &["one".into(), "two".into()],
    ))
    .unwrap();
    assert_eq!(
        post,
        json!({
            "injectSteps": [{"userMessage": "one"}, {"userMessage": "two"}],
            "terminationBehavior": "force_continue",
        })
    );

    let claude: Value = serde_json::from_str(&format_output(
        Format::Claude,
        None,
        &["use cargo test".into()],
    ))
    .unwrap();
    assert_eq!(claude["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    assert!(
        claude["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("use cargo test")
    );

    let gemini: Value =
        serde_json::from_str(&format_output(Format::Gemini, None, &["check lint".into()])).unwrap();
    assert_eq!(gemini["hookSpecificOutput"]["hookEventName"], "AfterTool");
    assert!(
        gemini["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("check lint")
    );

    let copilot: Value = serde_json::from_str(&format_output(
        Format::Copilot,
        None,
        &["keep it small".into()],
    ))
    .unwrap();
    assert!(
        copilot["additionalContext"]
            .as_str()
            .unwrap()
            .contains("keep it small")
    );
}

#[test]
fn parse_hook_input_reads_event_and_session_id_variants() {
    assert_eq!(
        parse_hook_input(
            br#"{"hookEventName":"PostInvocation","conversationId":"agy-123","invocationNum":2}"#
        ),
        HookInput {
            event: Some("PostInvocation".to_owned()),
            session_id: Some("agy-123".to_owned()),
        }
    );
    assert_eq!(
        parse_hook_input(br#"{"hook_event_name":"PostToolUse","session_id":"claude-1"}"#),
        HookInput {
            event: Some("PostToolUse".to_owned()),
            session_id: Some("claude-1".to_owned()),
        }
    );
    assert_eq!(
        parse_hook_input(br#"{"sessionId":"copilot-9"}"#),
        HookInput {
            event: None,
            session_id: Some("copilot-9".to_owned()),
        }
    );
    assert_eq!(
        parse_hook_input(br#"{"session_id":"   "}"#),
        HookInput::default()
    );
    assert_eq!(parse_hook_input(b"not json"), HookInput::default());
}

#[test]
fn block_text_renders_text_embedded_files_links_and_image_paths() {
    let dir = tempfile::tempdir().unwrap();
    let main_path = dir.path().join("main.rs");
    let data_path = dir.path().join("data.bin");
    let shot_path = dir.path().join("shot.png");
    let main_uri = url::Url::from_file_path(&main_path).unwrap().to_string();
    let data_uri = url::Url::from_file_path(&data_path).unwrap().to_string();

    let text_block = wire::ContentBlock::Text(wire::TextContent::new("check this"));
    let resource_block = wire::ContentBlock::Resource(wire::EmbeddedResource::new(
        wire::EmbeddedResourceResource::TextResourceContents(wire::TextResourceContents::new(
            "fn main() {}",
            main_uri,
        )),
    ));
    let link_block =
        wire::ContentBlock::ResourceLink(wire::ResourceLink::new("data.bin", data_uri));
    let image_block = wire::ContentBlock::Image(wire::ImageContent::new("AAAA", "image/png"));

    assert_eq!(block_text(&text_block, None).as_deref(), Some("check this"));
    assert_eq!(
        block_text(&resource_block, main_path.to_str()).as_deref(),
        Some(
            format!(
                "<file path=\"{}\">\nfn main() {{}}\n</file>",
                main_path.display()
            )
            .as_str()
        )
    );
    assert_eq!(
        block_text(&link_block, data_path.to_str()).as_deref(),
        Some(format!("@{}", data_path.display()).as_str())
    );
    assert_eq!(
        block_text(&image_block, shot_path.to_str()).as_deref(),
        Some(format!("@{}", shot_path.display()).as_str())
    );
}

#[test]
fn pop_reply_frame_encoding_matches_expected_base_size() {
    let empty = encode_frame(&PopReply::new(Vec::new())).unwrap();
    assert_eq!(empty.len() - 4, 34);
    let two = encode_frame(&PopReply::new(vec!["hi".to_owned(), "yo".to_owned()])).unwrap();
    assert_eq!(two.len() - 4, 34 + 4 + 1 + 4);
}

#[test]
fn antigravity_install_detect_and_uninstall_round_trip() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin").join("sheprd-acp");

    assert!(!detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));

    install::install(Target::Antigravity, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));

    let hooks_path = home
        .path()
        .join(".gemini/config/plugins/sheprd-steer/hooks.json");
    let hooks: Value =
        serde_json::from_str(&std::fs::read_to_string(&hooks_path).unwrap()).unwrap();
    assert_eq!(
        hooks["sheprd-steer"]["PreInvocation"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        hooks["sheprd-steer"]["PostInvocation"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Disabling the plugin in Antigravity's config.json disables detection.
    let config_path = home.path().join(".gemini/config/config.json");
    std::fs::write(
        &config_path,
        r#"{"plugins":{"sheprd-steer":{"enabled":false}}}"#,
    )
    .unwrap();
    assert!(!detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));
    std::fs::remove_file(&config_path).unwrap();

    // Idempotent re-install succeeds.
    install::install(Target::Antigravity, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));

    install::uninstall(Target::Antigravity, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));
}

#[test]
fn gemini_and_claude_install_preserve_existing_hooks_and_uninstall_cleanly() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin").join("sheprd-acp");

    let gemini_settings = home.path().join(".gemini/settings.json");
    std::fs::create_dir_all(gemini_settings.parent().unwrap()).unwrap();
    std::fs::write(
        &gemini_settings,
        r#"{"theme":"dark","hooks":{"AfterTool":[{"matcher":"shell","hooks":[{"type":"command","command":"echo user"}]}]}}"#,
    )
    .unwrap();

    install::install(Target::Gemini, home.path(), no_env, &bin).unwrap();
    install::install(Target::Gemini, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Gemini,
        Some(home.path()),
        no_env
    ));

    let value: Value =
        serde_json::from_str(&std::fs::read_to_string(&gemini_settings).unwrap()).unwrap();
    assert_eq!(value["theme"], "dark");
    assert_eq!(value["hooks"]["AfterTool"].as_array().unwrap().len(), 2);

    install::uninstall(Target::Gemini, home.path(), no_env).unwrap();
    let after: Value =
        serde_json::from_str(&std::fs::read_to_string(&gemini_settings).unwrap()).unwrap();
    assert_eq!(after["theme"], "dark");
    assert_eq!(after["hooks"]["AfterTool"].as_array().unwrap().len(), 1);
    assert!(!detect::installed_in(
        Agent::Gemini,
        Some(home.path()),
        no_env
    ));

    install::install(Target::Claude, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Claude,
        Some(home.path()),
        no_env
    ));
    install::uninstall(Target::Claude, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Claude,
        Some(home.path()),
        no_env
    ));
}

#[test]
fn copilot_install_and_uninstall_round_trip() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin").join("sheprd-acp");

    install::install(Target::Copilot, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Copilot,
        Some(home.path()),
        no_env
    ));

    install::uninstall(Target::Copilot, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Copilot,
        Some(home.path()),
        no_env
    ));
}

#[test]
fn detect_requires_enabled_command_hook_and_ignores_unrelated_strings() {
    let home = tempfile::tempdir().unwrap();
    let config_dir = home.path().join(".gemini/config");
    std::fs::create_dir_all(&config_dir).unwrap();

    // Mentioning `steer-pop` in an unrelated key or a disabled hook must not enable detection.
    std::fs::write(
        config_dir.join("hooks.json"),
        r#"{"disabled-steer":{"enabled":false,"PostInvocation":[{"type":"command","command":"sheprd-acp steer-pop --format antigravity"}]},"note":"steer-pop"}"#,
    )
    .unwrap();
    assert!(!detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));

    // Enabling a real invocation command hook enables detection.
    std::fs::write(
        config_dir.join("hooks.json"),
        r#"{"steer":{"PostInvocation":[{"type":"command","command":"sheprd-acp steer-pop --format antigravity"}]}}"#,
    )
    .unwrap();
    assert!(detect::installed_in(
        Agent::Antigravity,
        Some(home.path()),
        no_env
    ));

    // Unrelated setting value in Gemini settings.json does not enable detection.
    std::fs::write(
        home.path().join(".gemini/settings.json"),
        r#"{"note":"steer-pop"}"#,
    )
    .unwrap();
    assert!(!detect::installed_in(
        Agent::Gemini,
        Some(home.path()),
        no_env
    ));
}

#[test]
fn install_refuses_relative_binary_and_invalid_json() {
    let home = tempfile::tempdir().unwrap();
    let err = install::install(
        Target::Antigravity,
        home.path(),
        no_env,
        Path::new("sheprd-acp"),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Path(_)));

    let gemini_settings = home.path().join(".gemini/settings.json");
    std::fs::create_dir_all(gemini_settings.parent().unwrap()).unwrap();
    std::fs::write(&gemini_settings, "// comment\n{}").unwrap();
    let bin = home.path().join("sheprd-acp");
    let err = install::install(Target::Gemini, home.path(), no_env, &bin).unwrap_err();
    assert!(matches!(err, Error::Json { .. }));
}

#[test]
fn pop_from_unreachable_address_returns_empty() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.sock");
    assert!(pop_from_address(&missing, Some("s1")).is_empty());
}
