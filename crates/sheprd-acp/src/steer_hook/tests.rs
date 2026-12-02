#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{ffi::OsString, path::Path};

use acp::v1 as wire;
use serde_json::{Value, json};
use sheprd_chat_protocol::{Agent, Attachment, EndpointId};

use super::*;
use crate::cli::{Error as CliError, Parsed};

fn no_env(_: &str) -> Option<OsString> {
    None
}

#[test]
fn cli_parses_steer_pop_and_steer_install_options() {
    let id = EndpointId::random();
    let parsed = parse_pop(
        ["--format", "antigravity", "--endpoint", id.as_str()]
            .into_iter()
            .map(OsString::from),
    )
    .unwrap();
    assert_eq!(
        parsed,
        Parsed::SteerPop(PopOptions {
            endpoint: Some(id),
            format: Format::Antigravity,
        })
    );

    assert_eq!(
        parse_pop(std::iter::empty()).unwrap(),
        Parsed::SteerPop(PopOptions {
            endpoint: None,
            format: Format::Plain,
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
fn parse_hook_event_reads_camel_and_snake_case() {
    assert_eq!(
        parse_hook_event(br#"{"hookEventName":"PostInvocation","invocationNum":2}"#).as_deref(),
        Some("PostInvocation")
    );
    assert_eq!(
        parse_hook_event(br#"{"hook_event_name":"PostToolUse"}"#).as_deref(),
        Some("PostToolUse")
    );
    assert_eq!(parse_hook_event(b"not json"), None);
}

#[test]
fn prompt_text_renders_text_embedded_files_links_and_image_paths() {
    let blocks = vec![
        wire::ContentBlock::Text(wire::TextContent::new("check this")),
        wire::ContentBlock::Resource(wire::EmbeddedResource::new(
            wire::EmbeddedResourceResource::TextResourceContents(wire::TextResourceContents::new(
                "fn main() {}",
                "file:///work/main.rs",
            )),
        )),
        wire::ContentBlock::ResourceLink(wire::ResourceLink::new(
            "data.bin",
            "file:///work/data.bin",
        )),
        wire::ContentBlock::Image(wire::ImageContent::new("AAAA", "image/png")),
    ];
    let attachments = vec![
        Attachment {
            path: "/work/main.rs".to_owned(),
        },
        Attachment {
            path: "/work/shot.png".to_owned(),
        },
    ];
    let text = prompt_text(&blocks, &attachments);
    assert!(text.contains("check this"));
    assert!(text.contains("<file path=\"/work/main.rs\">\nfn main() {}\n</file>"));
    assert!(text.contains("@/work/data.bin"));
    assert!(text.contains("@/work/shot.png"));
}

#[test]
fn antigravity_install_detect_and_uninstall_round_trip() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin").join("sheprd-acp");

    assert!(!detect::installed_in(
        Agent::Antigravity,
        cwd.path(),
        Some(home.path()),
        no_env
    ));

    install::install(Target::Antigravity, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Antigravity,
        cwd.path(),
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
        cwd.path(),
        Some(home.path()),
        no_env
    ));
    std::fs::remove_file(&config_path).unwrap();

    // Idempotent re-install succeeds.
    install::install(Target::Antigravity, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Antigravity,
        cwd.path(),
        Some(home.path()),
        no_env
    ));

    install::uninstall(Target::Antigravity, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Antigravity,
        cwd.path(),
        Some(home.path()),
        no_env
    ));
}

#[test]
fn gemini_and_claude_install_preserve_existing_hooks_and_uninstall_cleanly() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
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
        cwd.path(),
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
        cwd.path(),
        Some(home.path()),
        no_env
    ));

    install::install(Target::Claude, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Claude,
        cwd.path(),
        Some(home.path()),
        no_env
    ));
    install::uninstall(Target::Claude, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Claude,
        cwd.path(),
        Some(home.path()),
        no_env
    ));
}

#[test]
fn copilot_install_and_uninstall_round_trip() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin").join("sheprd-acp");

    install::install(Target::Copilot, home.path(), no_env, &bin).unwrap();
    assert!(detect::installed_in(
        Agent::Copilot,
        cwd.path(),
        Some(home.path()),
        no_env
    ));

    install::uninstall(Target::Copilot, home.path(), no_env).unwrap();
    assert!(!detect::installed_in(
        Agent::Copilot,
        cwd.path(),
        Some(home.path()),
        no_env
    ));
}

#[test]
fn detect_finds_workspace_antigravity_hooks_up_to_git_root() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".git")).unwrap();
    let nested = root.path().join("crates/app");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(root.path().join(".agents")).unwrap();
    std::fs::write(
        root.path().join(".agents/hooks.json"),
        r#"{"steer":{"PostInvocation":[{"type":"command","command":"sheprd-acp steer-pop --format antigravity"}]}}"#,
    )
    .unwrap();

    assert!(detect::installed_in(
        Agent::Antigravity,
        &nested,
        None,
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
    assert!(pop_from_address(&missing).is_empty());
}
