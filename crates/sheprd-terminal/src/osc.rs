//! Pure, bounded parsers for terminal OSC extension protocols that `vte` /
//! `alacritty_terminal` do not interpret:
//!
//! - **OSC 7** — Working directory (`file://host/path`)
//! - **OSC 9;4** — ConEmu / Windows Terminal / Ghostty progress reporting
//! - **OSC 9 / OSC 777** — Desktop notifications
//! - **OSC 133** — FinalTerm / Ghostty semantic prompt marks (`A`/`B`/`C`/`D`)
//! - **OSC 7501** — Superlogical / Rex Program Status Protocol (+ `?` query)
//! - **OSC 7577** — Superlogical / Rex Program Resume Protocol (SHA-256 MAC)

use base64::{Engine as _, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;
use sha2::{Digest as _, Sha256};
use sheprd_backend::{
    BlockedKind, ProgramState, ProgramStatus, ProgressState, PromptMark, ResumeCommand,
    ResumeReport, TerminalNotification, TerminalProgress, WorkingDirectory,
};
use std::path::PathBuf;

/// Maximum OSC 7501 sequence length, introducer and terminator included.
pub(crate) const MAX_OSC_7501_BYTES: usize = 4096;
/// Maximum OSC 7577 sequence length, introducer and terminator included.
pub(crate) const MAX_OSC_7577_BYTES: usize = 2048;

const MAX_STATUS_APP_BYTES: usize = 32;
const MAX_STATUS_ID_BYTES: usize = 128;
const MAX_STATUS_ID_SEGMENTS: usize = 8;
const MAX_STATUS_ID_SEGMENT_BYTES: usize = 32;
const MAX_STATUS_TITLE_BYTES: usize = 192;
const MAX_STATUS_MSG_BYTES: usize = 2048;

const MAX_RESUME_ARGV: usize = 64;
const MAX_CWD_BYTES: usize = 4096;
const MAX_NOTIFICATION_TITLE_BYTES: usize = 192;
const MAX_NOTIFICATION_BODY_BYTES: usize = 2048;
const MAX_PENDING_REPLIES: usize = 32;

/// One parsed OSC extension payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Cwd(WorkingDirectory),
    Notification(TerminalNotification),
    ProgramStatus(ProgramStatus),
    Progress(TerminalProgress),
    Prompt(PromptMark),
    Resume(ResumeReport),
    /// OSC 7501 `?` capability query; `bel` records the query's terminator.
    StatusQuery {
        bel: bool,
    },
}

/// Returns whether an OSC string (beginning with `]` as held by `Scanner`)
/// belongs to an extension protocol handled by this module rather than `vte`.
pub(crate) fn is_handled(osc: &[u8]) -> bool {
    let Some(body) = osc.strip_prefix(b"]") else {
        return false;
    };
    body.starts_with(b"7;")
        || body.starts_with(b"9;")
        || body.starts_with(b"133;")
        || body.starts_with(b"777;")
        || body.starts_with(b"7501;")
        || body.starts_with(b"7577;")
}

/// Stateful helper that verifies OSC 7577 reports against a pane token and
/// queues bounded OSC 7501 `?` capability replies.
#[derive(Debug, Default)]
pub(crate) struct OscState {
    answer_status: bool,
    last_resume_time: u64,
    replies: Vec<Vec<u8>>,
    resume_token: Option<String>,
}

impl OscState {
    pub(crate) fn answer_status(&mut self) {
        self.answer_status = true;
    }

    /// Installs the pane's `OSC7577_TOKEN` secret. Tokens outside the spec's
    /// 22..=64 URL-safe ASCII range are ignored.
    pub(crate) fn set_resume_token(&mut self, token: String) {
        if token_is_valid(&token) {
            self.resume_token = Some(token);
        }
    }

    pub(crate) fn take_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.replies)
    }

    /// Parses one intercepted OSC payload (starting after `ESC ]`, without the
    /// terminator). `wire_len` is the full sequence length including `ESC ]`
    /// and the terminator, used to enforce spec caps.
    pub(crate) fn parse(&mut self, payload: &[u8], bel: bool, wire_len: usize) -> Option<Action> {
        let text = std::str::from_utf8(payload).ok()?;
        let (code, rest) = text.split_once(';')?;
        match code {
            "7" => parse_osc_7(rest).map(Action::Cwd),
            "9" => parse_osc_9(rest),
            "133" => parse_osc_133(rest).map(Action::Prompt),
            "777" => parse_osc_777(rest).map(Action::Notification),
            "7501" => {
                if wire_len > MAX_OSC_7501_BYTES {
                    return None;
                }
                let action = parse_osc_7501(rest, bel)?;
                if let Action::StatusQuery { bel } = action {
                    if self.answer_status && self.replies.len() < MAX_PENDING_REPLIES {
                        self.replies.push(status_query_reply(bel));
                    }
                    return None;
                }
                Some(action)
            }
            "7577" => {
                if wire_len > MAX_OSC_7577_BYTES {
                    return None;
                }
                let token = self.resume_token.as_deref()?;
                let report = parse_osc_7577(rest, token, self.last_resume_time)?;
                let time = match &report {
                    ResumeReport::Clear { time, .. } => *time,
                    ResumeReport::Set(cmd) => cmd.time,
                };
                self.last_resume_time = time;
                Some(Action::Resume(report))
            }
            _ => None,
        }
    }
}

fn status_query_reply(bel: bool) -> Vec<u8> {
    let mut reply =
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth"
            .to_vec();
    if bel {
        reply.push(0x07);
    } else {
        reply.extend_from_slice(b"\x1b\\");
    }
    reply
}

fn parse_osc_7(rest: &str) -> Option<PathBuf> {
    if rest.len() > MAX_CWD_BYTES * 3 {
        return None;
    }
    let after_scheme = rest
        .get(..7)
        .filter(|s| s.eq_ignore_ascii_case("file://"))?;
    let _ = after_scheme;
    let remainder = &rest[7..];
    let slash = remainder.find('/')?;
    let raw_path = &remainder[slash..];
    let decoded = percent_decode_str(raw_path).decode_utf8().ok()?;
    if decoded.is_empty() || decoded.len() > MAX_CWD_BYTES || decoded.chars().any(char::is_control)
    {
        return None;
    }
    Some(PathBuf::from(decoded.into_owned()))
}

fn parse_osc_9(rest: &str) -> Option<Action> {
    if let Some(progress) = rest.strip_prefix("4;") {
        return parse_osc_9_4(progress).map(Action::Progress);
    }
    if rest == "4" {
        return None;
    }
    let body = sanitize_single_or_multiline(rest, MAX_NOTIFICATION_BODY_BYTES, true)?;
    if body.is_empty() {
        return None;
    }
    Some(Action::Notification(TerminalNotification {
        body,
        title: None,
    }))
}

fn parse_osc_9_4(rest: &str) -> Option<TerminalProgress> {
    let mut parts = rest.split(';');
    let state = match parts.next()? {
        "0" => ProgressState::Clear,
        "1" => ProgressState::Normal,
        "2" => ProgressState::Error,
        "3" => ProgressState::Indeterminate,
        "4" => ProgressState::Paused,
        _ => return None,
    };
    let value = match parts.next() {
        None | Some("") => None,
        Some(raw) => {
            let n: u8 = raw.parse().ok()?;
            if n > 100 {
                return None;
            }
            Some(n)
        }
    };
    let value = match state {
        ProgressState::Clear | ProgressState::Indeterminate => None,
        ProgressState::Normal | ProgressState::Error | ProgressState::Paused => value,
    };
    Some(TerminalProgress { state, value })
}

fn parse_osc_777(rest: &str) -> Option<TerminalNotification> {
    let after_notify = rest.strip_prefix("notify;")?;
    let (raw_title, raw_body) = after_notify.split_once(';')?;
    let title = sanitize_single_or_multiline(raw_title, MAX_NOTIFICATION_TITLE_BYTES, false)?;
    let body = sanitize_single_or_multiline(raw_body, MAX_NOTIFICATION_BODY_BYTES, true)?;
    if title.is_empty() && body.is_empty() {
        return None;
    }
    Some(TerminalNotification {
        body,
        title: (!title.is_empty()).then_some(title),
    })
}

fn parse_osc_133(rest: &str) -> Option<PromptMark> {
    let mut parts = rest.split(';');
    match parts.next()? {
        "A" => Some(PromptMark::PromptStart),
        "B" => Some(PromptMark::CommandStart),
        "C" => Some(PromptMark::CommandExecuted),
        "D" => {
            let exit_code = parts.next().and_then(|token| {
                // Only accept a bare integer exit status, not `key=value` options.
                (!token.is_empty() && !token.contains('=')).then(|| token.parse::<i32>().ok())?
            });
            Some(PromptMark::CommandFinished { exit_code })
        }
        _ => None,
    }
}

fn parse_osc_7501(rest: &str, bel: bool) -> Option<Action> {
    if rest == "?" {
        return Some(Action::StatusQuery { bel });
    }
    let mut state: Option<ProgramState> = None;
    let mut id: Option<String> = None;
    let mut kind: Option<BlockedKind> = None;
    let mut progress: Option<u8> = None;
    let mut app: Option<String> = None;
    let mut title: Option<String> = None;
    let mut msg: Option<String> = None;

    for pair in rest.split(':') {
        let (key, value) = pair.split_once('=')?;
        if key.is_empty() {
            return None;
        }
        match key {
            "state" => {
                if state.is_some() {
                    return None;
                }
                state = Some(match value {
                    "blocked" => ProgramState::Blocked,
                    "clear" => ProgramState::Clear,
                    "done" => ProgramState::Done,
                    "error" => ProgramState::Error,
                    "idle" => ProgramState::Idle,
                    "working" => ProgramState::Working,
                    _ => return None,
                });
            }
            "id" => {
                if id.is_some() || !valid_status_id(value) {
                    return None;
                }
                id = Some(value.to_owned());
            }
            "kind" => {
                if kind.is_some() {
                    return None;
                }
                kind = Some(match value {
                    "auth" => BlockedKind::Auth,
                    "permission" => BlockedKind::Permission,
                    "question" => BlockedKind::Question,
                    _ => return None,
                });
            }
            "progress" => {
                if progress.is_some() {
                    return None;
                }
                let n: u8 = value.parse().ok()?;
                if n > 100 {
                    return None;
                }
                progress = Some(n);
            }
            "app" => {
                if app.is_some()
                    || value.is_empty()
                    || value.len() > MAX_STATUS_APP_BYTES
                    || !value.bytes().all(|b| (0x21..=0x7e).contains(&b))
                {
                    return None;
                }
                app = Some(value.to_owned());
            }
            "title" => {
                if title.is_some() {
                    return None;
                }
                title = Some(decode_base64_text(value, MAX_STATUS_TITLE_BYTES, false)?);
            }
            "msg" => {
                if msg.is_some() {
                    return None;
                }
                msg = Some(decode_base64_text(value, MAX_STATUS_MSG_BYTES, true)?);
            }
            // Ignore unknown keys for forward compatibility.
            _ => {}
        }
    }

    let state = state?;
    if kind.is_some() && state != ProgramState::Blocked {
        kind = None;
    }
    if progress.is_some() && !matches!(state, ProgramState::Working | ProgramState::Blocked) {
        progress = None;
    }
    Some(Action::ProgramStatus(ProgramStatus {
        app,
        id,
        kind,
        msg,
        progress,
        state,
        title,
    }))
}

fn valid_status_id(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_STATUS_ID_BYTES {
        return false;
    }
    let mut segments = 0usize;
    for seg in value.split('/') {
        segments += 1;
        if segments > MAX_STATUS_ID_SEGMENTS
            || seg.is_empty()
            || seg.len() > MAX_STATUS_ID_SEGMENT_BYTES
            || !seg.bytes().all(|b| (0x21..=0x7e).contains(&b))
        {
            return false;
        }
    }
    true
}

fn parse_osc_7577(rest: &str, token: &str, last_time: u64) -> Option<ResumeReport> {
    let (body, mac_hex) = rest.rsplit_once(":mac=")?;
    if mac_hex.len() != 64 || !verify_mac(body, token, mac_hex) {
        return None;
    }

    let mut pid: Option<u32> = None;
    let mut time: Option<u64> = None;
    let mut argv: Option<Vec<String>> = None;
    let mut cwd: Option<String> = None;
    let mut clear = false;

    for pair in body.split(':') {
        let (key, value) = pair.split_once('=')?;
        match key {
            "pid" => {
                if pid.is_some() {
                    return None;
                }
                let parsed: u32 = value.parse().ok()?;
                if parsed == 0 {
                    return None;
                }
                pid = Some(parsed);
            }
            "time" => {
                if time.is_some() {
                    return None;
                }
                time = Some(value.parse().ok()?);
            }
            "clear" => {
                if clear || value != "1" {
                    return None;
                }
                clear = true;
            }
            "argv" => {
                if argv.is_some() || value.is_empty() {
                    return None;
                }
                let mut decoded = Vec::new();
                for item in value.split(',') {
                    if decoded.len() >= MAX_RESUME_ARGV {
                        return None;
                    }
                    decoded.push(decode_base64_text(item, MAX_OSC_7577_BYTES, false)?);
                }
                if decoded.is_empty() || decoded[0].is_empty() {
                    return None;
                }
                argv = Some(decoded);
            }
            "cwd" => {
                if cwd.is_some() {
                    return None;
                }
                let path = decode_base64_text(value, MAX_OSC_7577_BYTES, false)?;
                if path.is_empty() {
                    return None;
                }
                cwd = Some(path);
            }
            _ => {}
        }
    }

    let pid = pid?;
    let time = time?;
    // Strictly monotonic timestamps prevent replay of older reports.
    if time <= last_time {
        return None;
    }

    if clear {
        if argv.is_some() || cwd.is_some() {
            return None;
        }
        return Some(ResumeReport::Clear { pid, time });
    }
    let argv = argv?;
    Some(ResumeReport::Set(ResumeCommand {
        argv,
        cwd,
        pid,
        time,
    }))
}

fn token_is_valid(token: &str) -> bool {
    (22..=64).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn verify_mac(body: &str, token: &str, mac_hex: &str) -> bool {
    let mut expected = [0u8; 32];
    let mut hasher = Sha256::new();
    hasher.update(body.as_bytes());
    hasher.update(b":");
    hasher.update(token.as_bytes());
    expected.copy_from_slice(&hasher.finalize());

    let Some(provided) = decode_hex_32(mac_hex) else {
        return false;
    };
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(provided.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[index * 2])?;
        let lo = hex_nibble(bytes[index * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_base64_text(encoded: &str, max_bytes: usize, allow_newlines: bool) -> Option<String> {
    if encoded.len() > max_bytes.div_ceil(3) * 4 + 4 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if bytes.len() > max_bytes {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    if text
        .chars()
        .any(|c| char::is_control(c) && (!allow_newlines || !matches!(c, '\n' | '\t')))
    {
        return None;
    }
    Some(text)
}

fn sanitize_single_or_multiline(
    raw: &str,
    max_bytes: usize,
    allow_newlines: bool,
) -> Option<String> {
    if raw.len() > max_bytes {
        return None;
    }
    if raw
        .chars()
        .any(|c| char::is_control(c) && (!allow_newlines || !matches!(c, '\n' | '\t')))
    {
        return None;
    }
    Some(raw.to_owned())
}
