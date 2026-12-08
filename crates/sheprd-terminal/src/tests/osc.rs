use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest as _, Sha256};
use std::path::PathBuf;

fn sign_7577(body: &str, token: &str) -> String {
    use std::fmt::Write as _;
    let digest = Sha256::digest(format!("{body}:{token}"));
    let mac = digest.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    });
    format!("\x1b]7577;{body}:mac={mac}\x1b\\")
}

#[test]
fn osc_7501_program_status_fields_and_fragmentation() {
    let title = STANDARD.encode("Running tests");
    let msg = STANDARD.encode("3 of 10 suites\ndone");
    let seq = format!(
        "\x1b]7501;state=blocked:id=build/tests:kind=permission:progress=42:app=claude-code:title={title}:msg={msg}:unknown=ignored\x1b\\"
    );
    let mut emu = emulator(10, 2);
    for byte in seq.as_bytes() {
        emu.feed(&[*byte]);
    }
    assert_eq!(
        emu.take_events(),
        [Event::ProgramStatus(ProgramStatus {
            app: Some("claude-code".into()),
            id: Some("build/tests".into()),
            kind: Some(BlockedKind::Permission),
            msg: Some("3 of 10 suites\ndone".into()),
            progress: Some(42),
            state: ProgramState::Blocked,
            title: Some("Running tests".into()),
        })]
    );
    assert!(emu.take_events().is_empty());
    assert_eq!(line(&emu.frame(), 0), "");
}

#[test]
fn osc_7501_enforces_state_constraints_and_bounds() {
    // `kind` is dropped unless blocked; `progress` is dropped unless working/blocked.
    let mut emu = fed(
        10,
        2,
        b"\x1b]7501;state=done:kind=permission:progress=80:app=herdr-acp\x07",
    );
    assert_eq!(
        emu.take_events(),
        [Event::ProgramStatus(ProgramStatus {
            app: Some("herdr-acp".into()),
            id: None,
            kind: None,
            msg: None,
            progress: None,
            state: ProgramState::Done,
            title: None,
        })]
    );
    // Out-of-range progress, invalid state, missing state, and oversized sequence are rejected.
    emu.feed(b"\x1b]7501;state=working:progress=101\x07");
    emu.feed(b"\x1b]7501;state=bogus\x07");
    emu.feed(b"\x1b]7501;app=claude\x07");
    let huge = format!("\x1b]7501;state=working:msg={}\x1b\\", "AAAA".repeat(1200));
    emu.feed(huge.as_bytes());
    assert!(emu.take_events().is_empty());
    // Text after rejected sequences still renders cleanly.
    emu.feed(b"ok");
    assert_eq!(line(&emu.frame(), 0), "ok");
}

#[test]
fn osc_7501_query_replies_matching_terminator_when_enabled() {
    let mut silent = fed(10, 2, b"\x1b]7501;?\x07\x1b]7501;?\x1b\\");
    assert!(silent.take_replies().is_empty());
    assert!(silent.take_events().is_empty());

    let mut answering = emulator(10, 2).answering_status();
    answering.feed(b"\x1b]7501;?\x07\x1b]7501;?\x1b\\");
    let replies = String::from_utf8(answering.take_replies()).unwrap();
    assert_eq!(
        replies,
        "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07\
         \x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
    );
    assert!(answering.take_replies().is_empty());
}

#[test]
fn osc_7577_verifies_spec_vector_and_rejects_unauthenticated_or_replayed() {
    let vector = b"\x1b]7577;pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,\
        L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt\
        :mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b\x1b\\";

    // Without a token, OSC 7577 is silently ignored.
    let mut untrusted = fed(10, 2, vector);
    assert!(untrusted.take_events().is_empty());

    // Wrong token is rejected.
    let mut wrong = emulator(10, 2).with_resume_token("wrong-token-replace-me");
    wrong.feed(vector);
    assert!(wrong.take_events().is_empty());

    // Exact spec vector with the matching token succeeds.
    let mut emu = emulator(10, 2).with_resume_token("dummy-token-replace-me");
    emu.feed(vector);
    assert_eq!(
        emu.take_events(),
        [Event::Resume(ResumeReport::Set(ResumeCommand {
            argv: vec![
                "nvim".into(),
                "-S".into(),
                "/home/user/.local/state/nvim/sessions/8f2c1d.vim".into(),
            ],
            cwd: None,
            pid: 74877,
            time: 1795543200,
        }))]
    );

    // Replaying the same timestamp is rejected.
    emu.feed(vector);
    assert!(emu.take_events().is_empty());

    // Newer clear=1 report is accepted.
    let clear = sign_7577(
        "pid=74877:time=1795543201:clear=1",
        "dummy-token-replace-me",
    );
    emu.feed(clear.as_bytes());
    assert_eq!(
        emu.take_events(),
        [Event::Resume(ResumeReport::Clear {
            pid: 74877,
            time: 1795543201,
        })]
    );

    // Clear combined with argv is rejected even when validly signed.
    let both = sign_7577(
        "pid=74877:time=1795543202:clear=1:argv=bnZpbQ==",
        "dummy-token-replace-me",
    );
    emu.feed(both.as_bytes());
    assert!(emu.take_events().is_empty());
}

#[test]
fn osc_7_reports_percent_decoded_working_directory_and_deduplicates() {
    let mut emu = fed(10, 2, b"\x1b]7;file://host.local/tmp/my%20repo\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Cwd(PathBuf::from("/tmp/my repo"))]
    );
    // Same directory again emits nothing.
    emu.feed(b"\x1b]7;file://host.local/tmp/my%20repo\x1b\\");
    assert!(emu.take_events().is_empty());
    // Invalid schemes or control chars are ignored.
    emu.feed(b"\x1b]7;https://example.com/foo\x07\x1b]7;file://host/bad%00path\x07");
    assert!(emu.take_events().is_empty());
}

#[test]
fn osc_9_4_progress_and_osc_9_777_notifications() {
    let mut emu = fed(10, 2, b"\x1b]9;4;1;65\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Progress(TerminalProgress {
            state: ProgressState::Normal,
            value: Some(65),
        })]
    );
    emu.feed(b"\x1b]9;4;3\x1b\\");
    assert_eq!(
        emu.take_events(),
        [Event::Progress(TerminalProgress {
            state: ProgressState::Indeterminate,
            value: None,
        })]
    );
    emu.feed(b"\x1b]9;4;0\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Progress(TerminalProgress {
            state: ProgressState::Clear,
            value: None,
        })]
    );
    // OSC 9 notification (not 9;4;...).
    emu.feed(b"\x1b]9;Build finished\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Notification(TerminalNotification {
            body: "Build finished".into(),
            title: None,
        })]
    );
    // OSC 777 notification with title and body.
    emu.feed(b"\x1b]777;notify;Cargo;All tests passed\x1b\\");
    assert_eq!(
        emu.take_events(),
        [Event::Notification(TerminalNotification {
            body: "All tests passed".into(),
            title: Some("Cargo".into()),
        })]
    );
    // Out-of-range progress is rejected.
    emu.feed(b"\x1b]9;4;1;150\x07");
    assert!(emu.take_events().is_empty());
}

#[test]
fn osc_133_semantic_prompt_marks() {
    let mut emu = fed(10, 2, b"\x1b]133;A\x07");
    assert_eq!(emu.take_events(), [Event::Prompt(PromptMark::PromptStart)]);
    emu.feed(b"\x1b]133;B\x07");
    assert_eq!(emu.take_events(), [Event::Prompt(PromptMark::CommandStart)]);
    emu.feed(b"\x1b]133;C\x1b\\");
    assert_eq!(
        emu.take_events(),
        [Event::Prompt(PromptMark::CommandExecuted)]
    );
    emu.feed(b"\x1b]133;D;127;aid=1\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Prompt(PromptMark::CommandFinished {
            exit_code: Some(127),
        })]
    );
    emu.feed(b"\x1b]133;D\x07");
    assert_eq!(
        emu.take_events(),
        [Event::Prompt(PromptMark::CommandFinished {
            exit_code: None
        })]
    );
}

#[test]
fn osc_7501_distinct_ids_and_osc_133_bursts_do_not_overwrite_each_other() {
    let mut emu = fed(
        10,
        2,
        b"\x1b]7501;state=working:app=codex\x07\
          \x1b]7501;state=done:app=codex\x07\
          \x1b]7501;state=working:id=build/tests:app=cargo\x07\
          \x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07",
    );
    let events = emu.take_events();
    assert_eq!(
        events,
        vec![
            Event::ProgramStatus(ProgramStatus {
                app: Some("codex".into()),
                id: None,
                kind: None,
                msg: None,
                progress: None,
                state: ProgramState::Done,
                title: None,
            }),
            Event::ProgramStatus(ProgramStatus {
                app: Some("cargo".into()),
                id: Some("build/tests".into()),
                kind: None,
                msg: None,
                progress: None,
                state: ProgramState::Working,
                title: None,
            }),
            Event::Prompt(PromptMark::CommandFinished { exit_code: Some(0) }),
            Event::Prompt(PromptMark::PromptStart),
            Event::Prompt(PromptMark::CommandStart),
        ]
    );
}
