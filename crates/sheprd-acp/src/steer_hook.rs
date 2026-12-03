//! Generic hook-based mid-turn steering (`steer-pop` and `steer-install`).
//!
//! ACP v1 has no standard mid-turn steering request, so ACP agents normally
//! stop and restart a turn on **Send now**. With a post-tool or invocation
//! hook calling `sheprd-acp steer-pop`, the running turn and active tool call
//! finish cleanly, and the hook pops any queued steering prompt over the
//! chat's existing private endpoint (`SHEPRD_CHAT_ENDPOINT`) and returns it in
//! the harness's own hook JSON format.

pub(crate) mod detect;
pub(crate) mod error;
pub(crate) mod install;

use std::{
    ffi::OsString,
    io::{self, BufReader, BufWriter, IsTerminal, Read, Write},
    path::Path,
    time::Duration,
};

use acp::v1 as wire;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sheprd_chat_protocol::{AGENT_CHAT_ENV, EndpointId, endpoint_address, read_frame, write_frame};
use sheprd_client::private_endpoint::Connection;

use crate::harness::out;

pub(crate) use error::Error;
pub(crate) use install::{InstallOptions, Target};

/// Subcommand that pops pending steering messages for a running chat.
pub(crate) const POP_COMMAND: &str = "steer-pop";
/// Subcommand that installs or removes a host steering hook.
pub(crate) const INSTALL_COMMAND: &str = "steer-install";
/// Private attach-socket frame type used only between `steer-pop` and `attach`.
pub(crate) const POP_TYPE: &str = "steer_pop";
/// Delivery acknowledgement sent by `steer-pop` after reading a non-empty reply.
pub(crate) const ACK_TYPE: &str = "steer_ack";

/// Bounded wait for the local chat endpoint so a hook never stalls its agent.
const POP_TIMEOUT: Duration = Duration::from_secs(2);
/// Bounded read limit for hook stdin JSON.
const MAX_STDIN_BYTES: u64 = 64 * 1024;

/// Output format for `sheprd-acp steer-pop`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Format {
    Antigravity,
    Claude,
    Copilot,
    Gemini,
    #[default]
    Plain,
}

impl Format {
    pub(crate) const NAMES: &'static str = "antigravity|claude|copilot|gemini|plain";

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::Claude => "claude",
            Self::Copilot => "copilot",
            Self::Gemini => "gemini",
            Self::Plain => "plain",
        }
    }
}

impl std::str::FromStr for Format {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "antigravity" => Ok(Self::Antigravity),
            "claude" => Ok(Self::Claude),
            "copilot" => Ok(Self::Copilot),
            "gemini" => Ok(Self::Gemini),
            "plain" => Ok(Self::Plain),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PopOptions {
    pub endpoint: Option<EndpointId>,
    pub format: Format,
    pub session_id: Option<String>,
}

/// Wire request sent as the first frame on the attach socket by `steer-pop`.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PopRequest {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Wire reply sent back by `attach` before awaiting delivery confirmation.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PopReply {
    #[serde(rename = "type")]
    pub kind: String,
    pub messages: Vec<String>,
}

impl PopReply {
    pub(crate) fn new(messages: Vec<String>) -> Self {
        Self {
            kind: POP_TYPE.to_owned(),
            messages,
        }
    }
}

/// Wire acknowledgement sent by `steer-pop` once it has received `PopReply`.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PopAck {
    #[serde(rename = "type")]
    pub kind: String,
}

impl PopAck {
    pub(crate) fn new() -> Self {
        Self {
            kind: ACK_TYPE.to_owned(),
        }
    }
}

/// Metadata extracted from a hook's stdin JSON payload.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct HookInput {
    pub event: Option<String>,
    pub session_id: Option<String>,
}

/// Parses `steer-pop [--format FORMAT] [--endpoint ID] [--session-id ID]`.
pub(crate) fn parse_pop(
    mut args: impl Iterator<Item = OsString>,
) -> Result<crate::cli::Parsed, crate::cli::Error> {
    let mut format = Format::Plain;
    let mut endpoint = None;
    let mut session_id = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(crate::cli::Parsed::Help),
            Some("--format") => {
                let raw = args
                    .next()
                    .ok_or(crate::cli::Error::MissingValue("--format"))?
                    .into_string()
                    .map_err(|_| crate::cli::Error::NotUtf8("--format"))?;
                format = raw
                    .parse()
                    .map_err(|()| crate::cli::Error::InvalidSteerFormat(raw))?;
            }
            Some("--endpoint") => {
                let raw = args
                    .next()
                    .ok_or(crate::cli::Error::MissingValue("--endpoint"))?
                    .into_string()
                    .map_err(|_| crate::cli::Error::NotUtf8("--endpoint"))?;
                endpoint = Some(
                    raw.parse()
                        .map_err(|_| crate::cli::Error::InvalidEndpoint(raw))?,
                );
            }
            Some("--session-id") => {
                let raw = args
                    .next()
                    .ok_or(crate::cli::Error::MissingValue("--session-id"))?
                    .into_string()
                    .map_err(|_| crate::cli::Error::NotUtf8("--session-id"))?;
                let trimmed = raw.trim();
                session_id = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            }
            _ => return Err(crate::cli::Error::UnknownOption(arg)),
        }
    }
    Ok(crate::cli::Parsed::SteerPop(PopOptions {
        endpoint,
        format,
        session_id,
    }))
}

/// Parses `steer-install [--uninstall] TARGET` arguments.
pub(crate) fn parse_install(
    args: impl Iterator<Item = OsString>,
) -> Result<crate::cli::Parsed, crate::cli::Error> {
    let mut uninstall = false;
    let mut target = None;
    for arg in args {
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(crate::cli::Parsed::Help),
            Some("--uninstall") => uninstall = true,
            Some(name) if !name.starts_with('-') && target.is_none() => {
                target = Some(
                    name.parse()
                        .map_err(|()| crate::cli::Error::InvalidSteerTarget(name.to_owned()))?,
                );
            }
            _ => return Err(crate::cli::Error::UnknownOption(arg)),
        }
    }
    let target = target.ok_or(crate::cli::Error::MissingValue("steer-install AGENT"))?;
    Ok(crate::cli::Parsed::SteerInstall(InstallOptions {
        target,
        uninstall,
    }))
}

/// Runs `sheprd-acp steer-pop`, never failing an agent hook when no Sheprd
/// chat is active or reachable.
pub(crate) fn run_pop(options: PopOptions) -> anyhow::Result<()> {
    let input = read_hook_input();
    let session_id = options.session_id.or(input.session_id);
    let endpoint = options.endpoint.or_else(|| {
        std::env::var(AGENT_CHAT_ENV)
            .ok()
            .and_then(|value| value.parse().ok())
    });
    // Without a session id identifying the calling agent session, never pop
    // prompts from an inherited chat endpoint.
    let messages = match (endpoint.as_ref().and_then(endpoint_address), session_id) {
        (Some(address), Some(session_id)) => pop_from_address(&address, Some(&session_id)),
        _ => Vec::new(),
    };
    let output = format_output(options.format, input.event.as_deref(), &messages);
    let mut stdout = io::stdout().lock();
    stdout.write_all(output.as_bytes())?;
    stdout.flush()?;
    Ok(())
}

/// Connects to `address`, sends one `steer_pop` frame bound to `session_id`,
/// acknowledges any non-empty reply, and returns the popped messages (or an
/// empty vector if unavailable, rejected, or unacknowledged).
pub(crate) fn pop_from_address(address: &Path, session_id: Option<&str>) -> Vec<String> {
    let Ok(connection) = Connection::connect(address, POP_TIMEOUT) else {
        return Vec::new();
    };
    let Ok((mut reader, writer, _closer)) = connection.split() else {
        return Vec::new();
    };
    if reader.set_timeout(Some(POP_TIMEOUT)).is_err() {
        return Vec::new();
    }
    let mut reader = BufReader::new(reader);
    let mut writer = BufWriter::new(writer);
    let request = PopRequest {
        kind: POP_TYPE.to_owned(),
        session_id: session_id.map(str::to_owned),
    };
    if write_frame(&mut writer, &request).is_err() {
        return Vec::new();
    }
    let messages = match read_frame::<_, PopReply>(&mut reader) {
        Ok(Some(reply)) if reply.kind == POP_TYPE => reply.messages,
        _ => return Vec::new(),
    };
    if !messages.is_empty() && write_frame(&mut writer, &PopAck::new()).is_err() {
        // The server did not receive confirmation, so it will keep the prompts
        // queued; return empty to avoid duplicate delivery.
        return Vec::new();
    }
    messages
}

/// Formats `messages` for `format` and optional hook `event` name.
pub(crate) fn format_output(format: Format, event: Option<&str>, messages: &[String]) -> String {
    if messages.is_empty() {
        return match format {
            Format::Plain => String::new(),
            Format::Antigravity | Format::Claude | Format::Copilot | Format::Gemini => {
                "{}\n".to_owned()
            }
        };
    }
    let joined = messages.join("\n\n");
    match format {
        Format::Plain => format!("{joined}\n"),
        Format::Antigravity => {
            let steps: Vec<Value> = messages
                .iter()
                .map(|message| json!({ "userMessage": message }))
                .collect();
            let mut payload = serde_json::Map::new();
            payload.insert("injectSteps".to_owned(), Value::Array(steps));
            if event == Some("PostInvocation") {
                payload.insert(
                    "terminationBehavior".to_owned(),
                    Value::String("force_continue".to_owned()),
                );
            }
            format!("{}\n", Value::Object(payload))
        }
        Format::Claude => {
            let event_name = event.unwrap_or("PostToolUse");
            let payload = json!({
                "hookSpecificOutput": {
                    "hookEventName": event_name,
                    "additionalContext": wrap_additional_context(&joined),
                }
            });
            format!("{payload}\n")
        }
        Format::Gemini => {
            let event_name = event.unwrap_or("AfterTool");
            let payload = json!({
                "hookSpecificOutput": {
                    "hookEventName": event_name,
                    "additionalContext": wrap_additional_context(&joined),
                }
            });
            format!("{payload}\n")
        }
        Format::Copilot => {
            let payload = json!({
                "additionalContext": wrap_additional_context(&joined),
            });
            format!("{payload}\n")
        }
    }
}

fn wrap_additional_context(text: &str) -> String {
    format!("The user sent a steering message while you were working:\n\n{text}")
}

/// Converts a single prepared content block (with the exact attachment path it
/// came from, if any) into text suitable for hook-based steering delivery.
pub(crate) fn block_text(
    block: &wire::ContentBlock,
    attachment_path: Option<&str>,
) -> Option<String> {
    match block {
        wire::ContentBlock::Text(content) if !content.text.trim().is_empty() => {
            Some(content.text.clone())
        }
        wire::ContentBlock::Resource(resource) => {
            if let wire::EmbeddedResourceResource::TextResourceContents(file) = &resource.resource {
                Some(out::embedded_file(&file.uri, &file.text))
            } else {
                None
            }
        }
        wire::ContentBlock::ResourceLink(link) => Some(format!("@{}", out::file_path(&link.uri))),
        wire::ContentBlock::Image(_) => attachment_path.map(|path| format!("@{path}")),
        _ => None,
    }
}

/// Extracts hook event and session id from bounded JSON on stdin when piped.
fn read_hook_input() -> HookInput {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return HookInput::default();
    }
    let mut buf = Vec::new();
    if stdin
        .lock()
        .take(MAX_STDIN_BYTES + 1)
        .read_to_end(&mut buf)
        .is_err()
        || buf.is_empty()
        || buf.len() as u64 > MAX_STDIN_BYTES
    {
        return HookInput::default();
    }
    parse_hook_input(&buf)
}

pub(crate) fn parse_hook_input(bytes: &[u8]) -> HookInput {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return HookInput::default();
    };
    let field = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            value
                .get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
    };
    HookInput {
        event: field(&["hookEventName", "hook_event_name"]),
        session_id: field(&["conversationId", "sessionId", "session_id"]),
    }
}

#[cfg(test)]
mod tests;
