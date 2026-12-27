use super::*;
use crate::teleport::launch::Work;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use sheprd_core_client::wire::StatusState;

/// IDs of two Sheprd tmux sessions, as the adapter names them.
pub(in crate::teleport) const SHELL: &str = "tmux-00000000-0000-4000-8000-000000000001";
pub(in crate::teleport) const CLAUDE: &str = "tmux-00000000-0000-4000-8000-000000000002";
/// PIDs past any system's limit, so `/proc` never describes them.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const SHELL_PID: u32 = 4_194_398;
#[cfg(any(target_os = "linux", target_os = "macos"))]
const CLAUDE_PID: u32 = 4_194_399;

fn section(id: &str, lines: &[&str]) -> String {
    let mut text = format!("\u{1e}{id}\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text
}

#[test]
fn a_shell_at_its_prompt_is_a_shell() {
    let output = section("s", &["10|/w/app", "10", "ps", "-zsh"]);
    let found = parse_terminals(&output).unwrap();
    assert_eq!(found["s"].work(), Work::Shell);
    assert_eq!(found["s"].cwd().as_deref(), Some("/w/app"));
}

fn hex_cmdline(args: &[&str]) -> String {
    let mut out = String::new();
    for arg in args {
        for b in arg.as_bytes() {
            out.push_str(&format!(" {b:02x}"));
        }
        out.push_str(" 00");
    }
    out
}

#[test]
fn a_foreground_agent_is_found_by_its_arguments() {
    let output = section("c", &["10|/w|x", "11", "ps", "claude --model opus"]);
    let found = parse_terminals(&output).unwrap();
    assert_eq!(
        found["c"].cwd().as_deref(),
        Some("/w|x"),
        "a path keeps its bars"
    );
    assert_eq!(
        found["c"].work(),
        Work::Agent {
            name: "claude".into(),
            argv: vec!["claude".into(), "--model".into(), "opus".into()],
        }
    );
    // An agent run by Node, read from `/proc` with its arguments intact.
    let output = section(
        "x",
        &[
            "10|/w",
            "12",
            "hex",
            &hex_cmdline(&["node", "/opt/bin/codex", "--model", "gpt 5"]),
        ],
    );
    let found = parse_terminals(&output).unwrap();
    let Work::Agent { name, argv } = found["x"].work() else {
        panic!("Codex is an agent: {:?}", found["x"].work());
    };
    assert_eq!(name, "codex");
    assert_eq!(argv[3], "gpt 5");
}

#[test]
fn arguments_from_ps_are_marked_joined_and_from_proc_whole() {
    let joined = parse_terminals(&section("c", &["10|/w", "11", "ps", "vim a b"])).unwrap();
    assert!(joined["c"].foreground.as_ref().unwrap().joined);
    let whole = parse_terminals(&section(
        "c",
        &["10|/w", "11", "hex", &hex_cmdline(&["vim", "a b"])],
    ))
    .unwrap();
    let front = whole["c"].foreground.as_ref().unwrap();
    assert!(!front.joined);
    assert_eq!(front.argv, ["vim", "a b"]);
    // Empty arguments and control bytes (including `\u{1e}` and `\u{1f}`)
    // survive hex framing intact.
    let tricky = parse_terminals(&section(
        "c",
        &[
            "10|/w",
            "11",
            "hex",
            &hex_cmdline(&[
                "python",
                "worker.py",
                "--name",
                "",
                "--dry\u{1f}run",
                "\u{1e}end",
                "--last",
                "",
            ]),
        ],
    ))
    .unwrap();
    assert_eq!(
        tricky["c"].foreground.as_ref().unwrap().argv,
        [
            "python",
            "worker.py",
            "--name",
            "",
            "--dry\u{1f}run",
            "\u{1e}end",
            "--last",
            "",
        ]
    );
    // Malformed hex fails closed rather than dropping arguments.
    assert!(parse_terminals(&section("c", &["10|/w", "11", "hex", "zz"])).is_err());
    assert!(parse_terminals(&section("c", &["10|/w", "11", "hex", "616"])).is_err());
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn real_od_dump_preserves_repeated_rows_and_control_bytes() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let repeated = "0".repeat(64);
    let args = ["python", &repeated, "", "--dry\u{1f}run", "\u{1e}end"];
    let mut raw = Vec::new();
    for arg in args {
        raw.extend_from_slice(arg.as_bytes());
        raw.push(0);
    }
    let mut child = Command::new("od")
        .args(["-An", "-v", "-tx1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&raw).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let dump = String::from_utf8(out.stdout).unwrap();
    let parsed = parse_terminals(&section("c", &["10|/w", "11", "hex", &dump])).unwrap();
    assert_eq!(parsed["c"].foreground.as_ref().unwrap().argv, args);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn this_computers_arguments_are_read_whole() {
    // This very process, its arguments read joined, gets them back whole.
    let me = std::process::id();
    let output = section("c", &["10|/w", &me.to_string(), "ps", "only joined"]);
    let mut found = parse_terminals(&output).unwrap();
    whole_arguments(&mut found);
    let front = found["c"].foreground.as_ref().unwrap();
    assert!(!front.joined);
    let expected: Vec<String> = std::env::args().collect();
    assert_eq!(front.argv, expected);
}

#[test]
fn a_session_tmux_does_not_know_is_left_out() {
    let output = section("gone", &[]) + &section("s", &["10|/w", "10", "ps", "zsh"]);
    let found = parse_terminals(&output).unwrap();
    assert!(!found.contains_key("gone"));
    assert!(found.contains_key("s"));
}

#[test]
fn a_program_that_cannot_be_read_is_never_taken_for_a_shell() {
    // Its arguments vanished between the reads.
    assert!(parse_terminals(&section("c", &["10|/w", "11", "ps", ""])).is_err());
    // The process table gave no foreground process.
    assert!(parse_terminals(&section("c", &["10|/w", ""])).is_err());
}

/// A host whose `tmux` and `ps` are scripts: tmux knows [`SHELL`], at a
/// prompt, and [`CLAUDE`], running Claude Code, and logs each call to
/// `$HOME/tmux-calls`. Claude Code's record of its process is in place.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::teleport) fn fake_tmux(home: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let tmux = format!(
        r#"#!/bin/sh
[ -t 0 ] || cat >/dev/null
printf '%s\n' "$*" >> "$HOME/tmux-calls"
case "$*" in
*display-message*={SHELL}:*) printf '{SHELL_PID}|/w/app\n' ;;
*display-message*={CLAUDE}:*) printf '{SHELL_PID}|/w/app/sub\n' ;;
*display-message*) echo "can't find session: x" >&2; exit 1 ;;
*paste-buffer*) [ -z "${{FAKE_NOTE:-}}" ] || printf 'fresh notes\n' > "$FAKE_NOTE" ;;
-V) echo 'tmux 3.5' ;;
esac
"#
    );
    let ps = format!(
        r#"#!/bin/sh
case "$*" in
*tpgid*) case "$*" in *{SHELL_PID}*) [ -e "$HOME/claude-front" ] && echo ' {CLAUDE_PID}' || echo ' {SHELL_PID}' ;; esac ;;
*args*{SHELL_PID}*) echo '-zsh' ;;
*args*{CLAUDE_PID}*) echo 'claude --model opus' ;;
*lstart*{CLAUDE_PID}*) echo 'Sat Nov  7 01:17:05 2026' ;;
esac
"#
    );
    for (name, script) in [("tmux", tmux), ("ps", ps)] {
        let path = bin.join(name);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let sessions = home.join(".claude/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::write(
        sessions.join(format!("{CLAUDE_PID}.json")),
        format!(
            r#"{{"pid":{CLAUDE_PID},"sessionId":"6941a392-5074-4ffb-abc7-b28c821b975e",
                "procStart":"Sat Nov  7 01:17:05 2026","status":"idle"}}"#
        ),
    )
    .unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::teleport) fn tmux_calls(home: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(home.join("tmux-calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::teleport) fn host(home: &std::path::Path) -> Host {
    let mut host = Host::new(&sheprd_client::ConnectTarget::Local).unwrap();
    host.env = vec![("HOME".into(), home.to_string_lossy().into_owned())];
    host
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn panes_are_read_from_tmux_and_the_process_table() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    std::fs::write(home.path().join("claude-front"), "").unwrap();
    let host = host(home.path());
    let cancelled = AtomicBool::new(false);
    let ids = [CLAUDE.to_owned(), "tmux-gone".to_owned()];
    let mut found = terminals(&host, &ids, &cancelled).unwrap();
    assert_eq!(found.len(), 1, "a session tmux lost is left out");
    assert_eq!(found[CLAUDE].cwd().as_deref(), Some("/w/app/sub"));
    assert!(!found[CLAUDE].idle(), "tmux reports no agent state");
    // Claude Code's record names the session, and says it is idle.
    let sessions = sessions(&host, &mut found, &cancelled).unwrap();
    assert_eq!(
        sessions.sessions[CLAUDE].value,
        "6941a392-5074-4ffb-abc7-b28c821b975e"
    );
    assert!(found[CLAUDE].idle());
    assert!(matches!(
        core::work(&found[CLAUDE], sessions.sessions.get(CLAUDE)),
        Work::Session { .. }
    ));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn a_busy_claude_is_not_idle() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    std::fs::write(home.path().join("claude-front"), "").unwrap();
    let record = home
        .path()
        .join(format!(".claude/sessions/{CLAUDE_PID}.json"));
    let text = std::fs::read_to_string(&record).unwrap();
    std::fs::write(&record, text.replace("\"idle\"", "\"busy\"")).unwrap();
    let host = host(home.path());
    let cancelled = AtomicBool::new(false);
    let mut found = terminals(&host, &[CLAUDE.to_owned()], &cancelled).unwrap();
    sessions(&host, &mut found, &cancelled).unwrap();
    assert_eq!(
        found[CLAUDE].status.as_ref().and_then(|s| s.state),
        Some(StatusState::Working)
    );
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn a_failing_tmux_fails_the_review() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    let tmux = home.path().join(".local/bin/tmux");
    std::fs::write(&tmux, "#!/bin/sh\necho 'server exploded' >&2\nexit 1\n").unwrap();
    let host = host(home.path());
    assert!(terminals(&host, &[SHELL.to_owned()], &AtomicBool::new(false)).is_err());
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn tmux_is_available_where_it_is_installed_and_built_in() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    let host = host(home.path());
    let cancelled = AtomicBool::new(false);
    assert_eq!(
        available(&host, &cancelled).unwrap(),
        cfg!(feature = "tmux")
    );
}

#[test]
#[cfg(all(feature = "tmux", any(target_os = "linux", target_os = "macos")))]
fn a_destination_tmux_starts_shells_types_lines_and_ends_them() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    let host = host(home.path());
    let started = start_shell(&host, "/w/sub dir").unwrap();
    assert!(
        sheprd_backend::TerminalId::new(started.as_str())
            .unwrap()
            .is_tmux()
    );
    type_line(&host, &started, "npm run dev", Step::Launch).unwrap();
    stop(&host, std::slice::from_ref(&started)).unwrap();
    let calls = tmux_calls(home.path());
    let new = calls
        .iter()
        .find(|call| call.contains("new-session"))
        .expect("a session is started");
    assert!(new.contains(&format!("-s {started}")));
    assert!(
        new.contains("SHEPRD_TMUX_METADATA="),
        "the app recognizes it"
    );
    assert!(new.contains("cd '/w/sub dir'"));
    let pane = format!("={started}:");
    assert!(
        calls
            .iter()
            .any(|c| c.contains("paste-buffer") && c.contains(&pane))
    );
    assert!(
        calls
            .iter()
            .any(|c| c.contains("send-keys") && c.ends_with("Enter"))
    );
    assert!(
        calls
            .iter()
            .any(|c| c == &format!("-u -L sheprd -f /dev/null kill-session -t ={started}"))
    );
}

#[test]
#[cfg(all(feature = "tmux", any(target_os = "linux", target_os = "macos")))]
fn a_handoff_waits_for_a_fresh_note_to_settle() {
    let home = tempfile::tempdir().unwrap();
    fake_tmux(home.path());
    let note = home.path().join("handoff-0.md");
    let cancelled = AtomicBool::new(false);
    let ask = |host: &Host, timeout| {
        prompt(
            host,
            SHELL,
            "write a note",
            &note.to_string_lossy(),
            Duration::from_secs(timeout),
            &cancelled,
        )
    };
    // An earlier move's note is gone before the agent is asked, so an agent
    // that writes nothing leaves no note to pass for its own.
    std::fs::write(&note, "stale notes").unwrap();
    let error = ask(&host(home.path()), 1).unwrap_err();
    assert!(matches!(
        error,
        Error::Script {
            step: Step::Handoff,
            ..
        }
    ));
    assert!(!note.exists());
    // The agent writes it once asked; the wait ends once it settles.
    let mut writing = host(home.path());
    writing
        .env
        .push(("FAKE_NOTE".into(), note.to_string_lossy().into_owned()));
    ask(&writing, 30).unwrap();
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "fresh notes\n");
    assert!(
        tmux_calls(home.path())
            .iter()
            .any(|c| c.contains("paste-buffer"))
    );
}

#[test]
fn a_chat_is_found_by_the_endpoint_it_reported() {
    let encode = |json: &str| URL_SAFE_NO_PAD.encode(json);
    let report = encode(r#"{"pid":7,"status":"idle","display":"Claude","endpoint":"ab12"}"#);
    assert_eq!(reported_endpoint(&report).as_deref(), Some("ab12"));
    assert_eq!(reported_endpoint(&encode(r#"{"endpoint":null}"#)), None);
    assert_eq!(reported_endpoint(""), None);
}
