//! Privacy-safe detection of Android (`adb`) and remote UI actions from chat
//! transcripts, driving click ripples, floating action pills, smart default
//! target selection, and mobile "On action" refreshes.
//!
//! Never exposes typed text, passwords, or arbitrary command arguments.

use crate::machine::live::ActionKind;
use sheprd_chat_protocol::{Entry, EntryKind, ToolKind, Transcript, screen::valid_target_id};

/// One sanitized action extracted from the latest relevant tool call in a chat.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DetectedDisplayAction {
    /// Entry ID of the tool call (monotonic within a transcript).
    pub(crate) entry_seq: u64,
    /// Optional Android serial explicitly named via `adb -s SERIAL`.
    pub(crate) serial: Option<String>,
    /// Kind of interaction (`Click` carries device pixel `(x, y)` for tap ripples).
    pub(crate) kind: ActionKind,
    /// Privacy-safe summary for the floating action pill.
    pub(crate) label: String,
    /// Whether this tool call explicitly targets an Android device (`adb`/`emulator`/`gradle`/`flutter`).
    pub(crate) prefers_android: bool,
}

/// Scans the most recent entries of `transcript` for `adb` / Android actions.
pub(crate) fn latest_from_transcript(transcript: &Transcript) -> Option<DetectedDisplayAction> {
    for entry in transcript.entries.iter().rev().take(48) {
        let EntryKind::Tool(tool) = &entry.kind else {
            continue;
        };
        if !matches!(tool.kind, ToolKind::Execute | ToolKind::Other) {
            continue;
        }
        let seq = entry.id.0;
        if let Some(action) = parse_command_text(seq, &tool.title) {
            return Some(action);
        }
    }
    None
}

/// Whether any tool call in `entries` used an Android device or display.
pub(crate) fn used_in(entries: &[Entry]) -> bool {
    entries.iter().any(|entry| match &entry.kind {
        EntryKind::Tool(tool) if matches!(tool.kind, ToolKind::Execute | ToolKind::Other) => {
            parse_command_text(entry.id.0, &tool.title).is_some()
        }
        _ => false,
    })
}

/// Parses a single shell command line into a privacy-safe display action.
pub(crate) fn parse_command_text(entry_seq: u64, raw: &str) -> Option<DetectedDisplayAction> {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let adb_pos = tokens.iter().position(|t| is_adb_bin(t));
    if let Some(pos) = adb_pos {
        return parse_adb_tokens(entry_seq, &tokens[pos + 1..]);
    }
    // Also recognize common Android dev commands to prefer Android device target.
    if tokens.iter().any(|t| {
        matches!(
            basename(t),
            "scrcpy" | "emulator" | "gradlew" | "./gradlew" | "flutter"
        )
    }) {
        let label = if tokens.iter().any(|t| basename(t) == "gradlew") {
            "Building Android app"
        } else if tokens.iter().any(|t| basename(t) == "flutter") {
            "Running Flutter"
        } else if tokens.iter().any(|t| basename(t) == "emulator") {
            "Starting emulator"
        } else {
            "Using Android device"
        };
        return Some(DetectedDisplayAction {
            entry_seq,
            serial: None,
            kind: ActionKind::Exec,
            label: label.to_owned(),
            prefers_android: true,
        });
    }
    None
}

fn is_adb_bin(token: &str) -> bool {
    matches!(basename(token), "adb" | "adb.exe")
}

fn basename(token: &str) -> &str {
    let trimmed = token.trim_matches(|c| matches!(c, '\'' | '"' | ';' | '(' | ')'));
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn parse_adb_tokens(entry_seq: u64, args: &[&str]) -> Option<DetectedDisplayAction> {
    let mut serial = None;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "-s" | "-t" => {
                if let Some(val) = args.get(i + 1) {
                    let clean = val.trim_matches(|c| matches!(c, '\'' | '"'));
                    if args[i] == "-s" && valid_target_id(clean) {
                        serial = Some(clean.to_owned());
                    }
                    i += 2;
                    continue;
                }
                i += 1;
            }
            "-d" | "-e" | "-a" => i += 1,
            "-H" | "-P" | "-L" => i += 2,
            _ => break,
        }
    }
    let sub = *args.get(i)?;
    let rest = args.get(i + 1..).unwrap_or(&[]);
    let (kind, label) = match sub {
        "install" | "install-multiple" | "install-multi-package" => {
            (ActionKind::Exec, "Installing app".to_owned())
        }
        "uninstall" => (ActionKind::Exec, "Uninstalling app".to_owned()),
        "push" => (ActionKind::Exec, "Pushing file to Android".to_owned()),
        "exec-out" if rest.first().is_some_and(|w| w.contains("screencap")) => {
            (ActionKind::Screenshot, "Taking screenshot".to_owned())
        }
        "shell" => parse_adb_shell(rest),
        "devices" | "logcat" | "forward" | "reverse" => {
            (ActionKind::Exec, "Inspecting Android device".to_owned())
        }
        _ => (ActionKind::Exec, "Running adb".to_owned()),
    };
    Some(DetectedDisplayAction {
        entry_seq,
        serial,
        kind,
        label,
        prefers_android: true,
    })
}

fn parse_adb_shell(rest: &[&str]) -> (ActionKind, String) {
    // Handle both `adb shell input tap X Y` and quoted `adb shell "input tap X Y"`.
    let joined;
    let words: Vec<&str> = if rest.len() == 1 {
        joined = rest[0].trim_matches(|c| matches!(c, '\'' | '"'));
        joined.split_whitespace().collect()
    } else {
        rest.iter()
            .map(|s| s.trim_matches(|c| matches!(c, '\'' | '"')))
            .collect()
    };
    match words.first().copied() {
        Some("input") => parse_input_subcommand(words.get(1..).unwrap_or(&[])),
        Some("am") => match words.get(1).copied() {
            Some("start" | "start-activity") => (ActionKind::Exec, "Launching app".to_owned()),
            Some("force-stop") => (ActionKind::Exec, "Stopping app".to_owned()),
            _ => (ActionKind::Exec, "Running Android action".to_owned()),
        },
        Some("screencap") => (ActionKind::Screenshot, "Taking screenshot".to_owned()),
        Some("monkey") => (ActionKind::Exec, "Launching app".to_owned()),
        Some("pm") => (ActionKind::Exec, "Managing packages".to_owned()),
        _ => (ActionKind::Exec, "Running adb shell".to_owned()),
    }
}

fn parse_input_subcommand(words: &[&str]) -> (ActionKind, String) {
    // Optional source selector: `input touchscreen tap X Y`
    let slice = match words.first().copied() {
        Some("touchscreen" | "keyboard" | "mouse" | "trackball" | "dpad" | "stylus") => {
            words.get(1..).unwrap_or(&[])
        }
        _ => words,
    };
    match slice.first().copied() {
        Some("tap") => {
            if let (Some(x), Some(y)) = (
                slice.get(1).and_then(|s| parse_coord(s)),
                slice.get(2).and_then(|s| parse_coord(s)),
            ) {
                return (
                    ActionKind::Click { x, y, count: 1 },
                    format!("Tapping ({x}, {y})"),
                );
            }
            (ActionKind::Exec, "Tapping screen".to_owned())
        }
        Some("swipe" | "draganddrop") => (ActionKind::Exec, "Swiping screen".to_owned()),
        // Strictly redact typed text so passwords/secrets never reach overlays or phones.
        Some("text") => (ActionKind::Type, "Typing text".to_owned()),
        Some("keyevent") => {
            let key = slice
                .get(1)
                .copied()
                .map(friendly_android_key)
                .unwrap_or("key");
            (ActionKind::Key, format!("Pressing {key}"))
        }
        _ => (ActionKind::Exec, "Sending Android input".to_owned()),
    }
}

fn parse_coord(token: &str) -> Option<u32> {
    let f: f32 = token.parse().ok()?;
    if f.is_finite() && (0.0..=16_384.0).contains(&f) {
        Some(f.round() as u32)
    } else {
        None
    }
}

fn friendly_android_key(token: &str) -> &'static str {
    match token {
        "3" | "KEYCODE_HOME" => "Home",
        "4" | "KEYCODE_BACK" => "Back",
        "26" | "KEYCODE_POWER" => "Power",
        "66" | "KEYCODE_ENTER" => "Enter",
        "67" | "KEYCODE_DEL" => "Backspace",
        "82" | "KEYCODE_MENU" => "Menu",
        "187" | "KEYCODE_APP_SWITCH" => "Recents",
        _ => "key",
    }
}
