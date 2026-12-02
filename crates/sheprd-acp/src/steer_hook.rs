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
use sheprd_chat_protocol::{
    AGENT_CHAT_ENV, Attachment, EndpointId, endpoint_address, read_frame, write_frame,
};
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
}

/// Wire request sent as the first frame on the attach socket by `steer-pop`.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PopRequest {
    #[serde(rename = "type")]
    pub kind: String,
}

/// Wire reply sent back by `attach` before closing the one-shot connection.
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

/// Parses `steer-pop [--format FORMAT] [--endpoint ID]` arguments.
pub(crate) fn parse_pop(
    mut args: impl Iterator<Item = OsString>,
) -> Result<crate::cli::Parsed, crate::cli::Error> {
    let mut format = Format::Plain;
    let mut endpoint = None;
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
            _ => return Err(crate::cli::Error::UnknownOption(arg)),
        }
    }
    Ok(crate::cli::Parsed::SteerPop(PopOptions {
        endpoint,
        format,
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
    let event = read_hook_event();
    let endpoint = options.endpoint.or_else(|| {
        std::env::var(AGENT_CHAT_ENV)
            .ok()
            .and_then(|value| value.parse().ok())
    });
    let messages = endpoint
        .as_ref()
        .and_then(endpoint_address)
        .map(|address| pop_from_address(&address))
        .unwrap_or_default();
    let output = format_output(options.format, event.as_deref(), &messages);
    let mut stdout = io::stdout().lock();
    stdout.write_all(output.as_bytes())?;
    stdout.flush()?;
    Ok(())
}

/// Connects to `address`, sends one `steer_pop` frame, and returns the popped
/// messages, or an empty vector if the endpoint is unavailable.
pub(crate) fn pop_from_address(address: &Path) -> Vec<String> {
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
    };
    if write_frame(&mut writer, &request).is_err() || writer.flush().is_err() {
        return Vec::new();
    }
    match read_frame::<_, PopReply>(&mut reader) {
        Ok(Some(reply)) if reply.kind == POP_TYPE => reply.messages,
        _ => Vec::new(),
    }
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

/// Converts a prepared prompt's content blocks and attachment paths into text
/// suitable for hook-based steering delivery.
pub(crate) fn prompt_text(blocks: &[wire::ContentBlock], attachments: &[Attachment]) -> String {
    let mut image_paths = attachments
        .iter()
        .filter(|attachment| crate::files::image_type(Path::new(&attachment.path)).is_some())
        .map(|attachment| attachment.path.as_str());
    let mut parts: Vec<String> = Vec::new();
    for block in blocks {
        match block {
            wire::ContentBlock::Text(content) if !content.text.trim().is_empty() => {
                parts.push(content.text.clone());
            }
            wire::ContentBlock::Resource(resource) => {
                if let wire::EmbeddedResourceResource::TextResourceContents(file) =
                    &resource.resource
                {
                    parts.push(out::embedded_file(&file.uri, &file.text));
                }
            }
            wire::ContentBlock::ResourceLink(link) => {
                parts.push(format!("@{}", out::file_path(&link.uri)));
            }
            wire::ContentBlock::Image(_) => {
                if let Some(path) = image_paths.next() {
                    parts.push(format!("@{path}"));
                }
            }
            _ => {}
        }
    }
    parts.join("\n\n")
}

/// Extracts the hook event name (`hookEventName` or `hook_event_name`) from
/// bounded JSON on stdin when stdin is piped.
fn read_hook_event() -> Option<String> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return None;
    }
    let mut buf = Vec::new();
    stdin
        .lock()
        .take(MAX_STDIN_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() || buf.len() as u64 > MAX_STDIN_BYTES {
        return None;
    }
    parse_hook_event(&buf)
}

pub(crate) fn parse_hook_event(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value
        .get("hookEventName")
        .or_else(|| value.get("hook_event_name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
