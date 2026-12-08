//! `sheprd-acp rail-mcp --endpoint ID`: stdio MCP server a chat gives its
//! agent to add, update, list, and remove structured panels in that chat's
//! right sidebar. Talks directly to the chat's attach endpoint and nothing
//! else; ends when its client closes stdin.

use std::{
    ffi::OsString,
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Command, CommandId, EndpointId, MAX_RAIL_PANELS, REVISION,
    RailPanel, ServerMessage, VERSION, endpoint_address, read_frame, write_frame,
};
use sheprd_client::private_endpoint::Connection;
use sheprd_mcp::{Annotations, Call, Handler, ServerInfo, Tool, ToolResult, UnknownTool};

/// The name agents know the server by.
pub(crate) const NAME: &str = "sheprd-rail";
/// The subcommand that serves it.
pub(crate) const COMMAND: &str = "rail-mcp";

const UPSERT: &str = "rail_upsert";
const REMOVE: &str = "rail_remove";
const LIST: &str = "rail_list";

const WAIT: Duration = Duration::from_secs(5);
const MAX_MESSAGES: usize = 4096;

/// Arguments that start the server for chat endpoint `id`.
pub(crate) fn args(id: &EndpointId) -> Vec<String> {
    vec![COMMAND.to_owned(), "--endpoint".to_owned(), id.to_string()]
}

/// Serves right-sidebar panel tools for chat endpoint `id` on stdio.
pub(crate) fn run(id: EndpointId) -> anyhow::Result<()> {
    let address = endpoint_address(&id).ok_or_else(|| anyhow::anyhow!("no chat endpoint dir"))?;
    let handler = RailHandler { address };
    let info = ServerInfo {
        name: NAME.to_owned(),
        title: Some("Sheprd right sidebar".to_owned()),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    sheprd_mcp::serve(info, BufReader::new(io::stdin()), io::stdout(), handler)?;
    Ok(())
}

pub(crate) struct RailHandler {
    pub(crate) address: PathBuf,
}

impl Handler for RailHandler {
    fn instructions(&mut self) -> Option<String> {
        Some(
            "These tools manage structured panels in this chat's right sidebar (beside Pull \
             requests, TODO, Shells, and Changed files). Use `rail_upsert` with a stable `id` \
             to create or update a live progress tracker, interactive checklist, metric grid, \
             item list, key-value metadata, score bar, table, or log tail in place without \
             spamming the transcript. Use `rail_remove` when finished."
                .to_owned(),
        )
    }

    fn tools(&mut self) -> Vec<Tool> {
        let write = Some(Annotations {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        });
        let read_only = Some(Annotations {
            read_only_hint: true,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        });
        vec![
            Tool {
                name: UPSERT.to_owned(),
                title: Some("Add or update a right-sidebar panel".to_owned()),
                description: format!(
                    "Create or replace a panel in this chat's right sidebar by stable `id` \
                     (up to {MAX_RAIL_PANELS} panels). Body components support: `progress`, \
                     `score`, `stat_strip`, `checklist` (read-only or `interactive: true` \
                     checkboxes), `list`, `grid` (2-3 cols of metrics), `metric`, `kv`, \
                     `callout`, `group`, `choice`, `toggle`, `actions` (`draft`/`send`/\
                     `open_url`/`copy`), `table`, `log`, `text`, and `divider`. Tones: \
                     `normal`, `muted`, `accent`, `success`, `warning`, `danger`, `purple`."
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "minLength": 1, "maxLength": 64 },
                        "title": { "type": "string", "minLength": 1, "maxLength": 160 },
                        "icon": { "type": "string" },
                        "pinned": { "type": "boolean" },
                        "badge": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string" },
                                "tone": { "type": "string" }
                            },
                            "required": ["text"]
                        },
                        "below_header": { "type": "object" },
                        "body": { "type": "array", "items": { "type": "object" } }
                    },
                    "required": ["id", "title", "body"]
                }),
                annotations: write,
            },
            Tool {
                name: REMOVE.to_owned(),
                title: Some("Remove a right-sidebar panel".to_owned()),
                description:
                    "Remove a previously added panel from this chat's right sidebar by `id`."
                        .to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "minLength": 1, "maxLength": 64 }
                    },
                    "required": ["id"]
                }),
                annotations: write,
            },
            Tool {
                name: LIST.to_owned(),
                title: Some("List right-sidebar panels".to_owned()),
                description: "List the panels currently shown in this chat's right sidebar."
                    .to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": {}
                }),
                annotations: read_only,
            },
        ]
    }

    fn call(&mut self, call: Call) -> Result<ToolResult, UnknownTool> {
        match call.name.as_str() {
            UPSERT => Ok(self.upsert(&call.arguments)),
            REMOVE => Ok(self.remove(&call.arguments)),
            LIST => Ok(self.list()),
            _ => Err(UnknownTool),
        }
    }
}

impl RailHandler {
    fn upsert(&self, args: &serde_json::Map<String, Value>) -> ToolResult {
        let panel: RailPanel = match serde_json::from_value(Value::Object(args.clone())) {
            Ok(panel) => panel,
            Err(error) => return ToolResult::error(format!("Invalid rail panel JSON: {error}")),
        };
        if let Err(error) = panel.validate() {
            return ToolResult::error(format!("Invalid rail panel: {error}"));
        }
        let id = panel.id.clone();
        let title = panel.title.clone();
        match send_command(&self.address, Command::UpsertRailPanel { panel }) {
            Ok(()) => ToolResult::text(format!("Updated right-sidebar panel `{id}` ({title}).")),
            Err(error) => ToolResult::error(error),
        }
    }

    fn remove(&self, args: &serde_json::Map<String, Value>) -> ToolResult {
        let Some(id) = args
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| sheprd_chat_protocol::rail::valid_id(id))
        else {
            return ToolResult::error("Give a valid panel `id`.");
        };
        match send_command(
            &self.address,
            Command::RemoveRailPanel { id: id.to_owned() },
        ) {
            Ok(()) => ToolResult::text(format!("Removed right-sidebar panel `{id}`.")),
            Err(error) => ToolResult::error(error),
        }
    }

    fn list(&self) -> ToolResult {
        match fetch_panels(&self.address) {
            Ok(panels) => match serde_json::to_string_pretty(&panels) {
                Ok(text) => ToolResult::text(text),
                Err(error) => ToolResult::error(format!("Could not format panels: {error}")),
            },
            Err(error) => ToolResult::error(error),
        }
    }
}

fn connect(address: &Path) -> Result<(impl Read, impl Write), String> {
    let connection = Connection::connect(address, WAIT)
        .map_err(|error| format!("Cannot reach chat: {error}"))?;
    let (mut reader, writer, _closer) = connection
        .split()
        .map_err(|error| format!("Cannot split chat connection: {error}"))?;
    reader
        .set_timeout(Some(WAIT))
        .map_err(|error| format!("Cannot set timeout: {error}"))?;
    let mut writer = BufWriter::new(writer);
    let hello = ClientMessage::Hello {
        auth: false,
        client: ClientKind::Cli,
        drafts: false,
        revision: REVISION,
        since: None,
        version: VERSION,
    };
    write_frame(&mut writer, &hello).map_err(|error| format!("Handshake failed: {error}"))?;
    writer
        .flush()
        .map_err(|error| format!("Handshake flush failed: {error}"))?;
    Ok((BufReader::new(reader), writer))
}

fn next_message(reader: &mut impl Read, deadline: Instant) -> Result<ServerMessage, String> {
    if Instant::now() >= deadline {
        return Err("Timed out waiting for chat response.".to_owned());
    }
    match read_frame(reader) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => Err("Chat closed the connection.".to_owned()),
        Err(error) => Err(format!("Chat protocol error: {error}")),
    }
}

fn send_command(address: &Path, command: Command) -> Result<(), String> {
    let (mut reader, mut writer) = connect(address)?;
    let id = CommandId::random();
    write_frame(&mut writer, &ClientMessage::Command { command, id })
        .map_err(|error| format!("Could not send command: {error}"))?;
    writer
        .flush()
        .map_err(|error| format!("Could not flush command: {error}"))?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match next_message(&mut reader, deadline)? {
            ServerMessage::Ack {
                id: acked,
                rejected,
            } if acked == id => {
                return match rejected {
                    Some(reason) => Err(reason.to_string()),
                    None => Ok(()),
                };
            }
            ServerMessage::Bye { .. } => return Err("Chat refused the connection.".to_owned()),
            _ => {}
        }
    }
    Err("Timed out waiting for acknowledgement.".to_owned())
}

fn fetch_panels(address: &Path) -> Result<Vec<RailPanel>, String> {
    let (mut reader, _writer) = connect(address)?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match next_message(&mut reader, deadline)? {
            ServerMessage::Snapshot { transcript, .. } => return Ok(transcript.rail_panels),
            ServerMessage::Bye { .. } => return Err("Chat refused the connection.".to_owned()),
            _ => {}
        }
    }
    Err("Timed out waiting for snapshot.".to_owned())
}

/// `rail-mcp`'s arguments: `--endpoint ID`.
pub(crate) fn parse(
    mut args: impl Iterator<Item = OsString>,
) -> Result<EndpointId, crate::cli::Error> {
    let mut endpoint = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--endpoint") => {
                let id = args
                    .next()
                    .ok_or(crate::cli::Error::MissingValue("--endpoint"))?;
                let id = id
                    .into_string()
                    .map_err(|_| crate::cli::Error::NotUtf8("--endpoint"))?;
                endpoint = Some(
                    id.parse()
                        .map_err(|_| crate::cli::Error::InvalidEndpoint(id))?,
                );
            }
            _ => return Err(crate::cli::Error::UnknownOption(arg)),
        }
    }
    endpoint.ok_or(crate::cli::Error::MissingValue("--endpoint"))
}
