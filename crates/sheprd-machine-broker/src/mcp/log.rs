//! The tools agents log with, alone or beside the machine tools.

use super::{BrokerTransport, server_info, tools};
use serde_json::{Map, Value, json};
use sheprd_machine_broker_client::protocol::{
    LogLevel, LogNote, LogResult, MAX_LOG_COMMAND_BYTES, MAX_LOG_LABEL_BYTES, MAX_LOG_TEXT_BYTES,
    Owner, OwnerContext, OwnerKind, Reply, Request,
};
use sheprd_mcp::{Call, Handler, Tool, ToolResult, UnknownTool};
use std::io::{BufRead, Write};

/// What an agent connected only to log is told.
const INSTRUCTIONS: &str = "Keeps a log of what you run, for the person to read in Sheprd VM. \
    Before a command that deletes or overwrites files or data, or that changes a system outside your \
    project, on any computer, call log_write. Run the command only once log_write succeeds, or the \
    person agrees to go on without it. When the command ends, call log_finish with the returned id. \
    This server runs nothing itself. Never include passwords or keys.";

pub(super) fn catalog() -> [Tool; 2] {
    let text = tools::str_prop;
    [
        tools::tool(
            "log_finish",
            "Log how a command went",
            "Adds the result to an entry log_write returned. Call it once the command has ended, also when it failed. A result cannot be changed.",
            tools::Effect::Write,
            json!({
                "id": tools::int_prop("The id log_write returned.", 1, i64::MAX as u64),
                "ok": { "type": "boolean", "description": "Whether it did what you wanted." },
                "exit_code": { "type": "integer", "description": "The command's exit status.", "minimum": i32::MIN, "maximum": i32::MAX },
                "message": text("What came of it, in a sentence, such as how much was deleted or why it failed.", MAX_LOG_TEXT_BYTES),
            }),
            &["id", "ok"],
        ),
        tools::tool(
            "log_write",
            "Log a command before running it",
            "Shows the person what you are about to run, on any computer. It only keeps your words: it runs and checks nothing. Call it before the command, then log_finish after. Without a command it keeps a note.",
            tools::Effect::Write,
            json!({
                "level": { "type": "string", "enum": ["info", "change", "destructive"], "description": "destructive if it deletes or overwrites anything, change if it changes something else, info if it only reads or is a note." },
                "message": text("Why, in a sentence the person understands.", MAX_LOG_TEXT_BYTES),
                "command": text("The exact command, without passwords or keys.", MAX_LOG_COMMAND_BYTES),
                "host": text("Name of the computer the command runs on, such as the SSH host. Required with command.", MAX_LOG_LABEL_BYTES),
                "folder": text("Folder it runs in.", MAX_LOG_LABEL_BYTES),
                "task": text("What the person asked you to do, in a few words. Use the same words for every entry of one task.", MAX_LOG_LABEL_BYTES),
                "project": tools::label_prop("Name of the repository or project you work in. A name, not a path."),
                "worktree": tools::label_prop("Name of the Git worktree or branch, given with project. A name, not a path."),
            }),
            &["level", "message"],
        ),
    ]
}

/// Calls `name` if it is one of these tools.
pub(super) fn call(
    transport: &mut impl BrokerTransport,
    owner: Owner,
    sent_from: Option<&str>,
    name: &str,
    args: &Map<String, Value>,
) -> Option<Result<ToolResult, String>> {
    match name {
        "log_write" => Some(write(transport, owner, sent_from, args)),
        "log_finish" => Some(finish(transport, owner, args)),
        _ => None,
    }
}

fn write(
    transport: &mut impl BrokerTransport,
    owner: Owner,
    sent_from: Option<&str>,
    args: &Map<String, Value>,
) -> Result<ToolResult, String> {
    let label = |key| {
        tools::opt_str(args, key, MAX_LOG_LABEL_BYTES).map(|value| {
            value
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        })
    };
    let note = LogNote {
        level: match tools::req_str(args, "level", 16)? {
            "info" => LogLevel::Info,
            "change" => LogLevel::Change,
            "destructive" => LogLevel::Destructive,
            other => {
                return Err(format!(
                    "invalid level '{other}'; expected info, change, or destructive"
                ));
            }
        },
        message: tools::req_str(args, "message", MAX_LOG_TEXT_BYTES)?.to_owned(),
        command: tools::opt_str(args, "command", MAX_LOG_COMMAND_BYTES)?
            .filter(|command| !command.trim().is_empty())
            .map(str::to_owned),
        host: label("host")?,
        folder: label("folder")?,
        task: label("task")?,
    };
    let entry = logged(
        transport,
        Request::LogWrite {
            owner,
            note,
            sent_from: sent_from.map(str::to_owned),
        },
    )?;
    let text = if entry.note.command.is_some() {
        format!(
            "Logged with id {0}. Once the command has ended, call log_finish with id {0}.",
            entry.id
        )
    } else {
        format!("Logged with id {}.", entry.id)
    };
    Ok(ToolResult::structured(
        text,
        super::picture::json_object(json!({ "id": entry.id })),
    ))
}

fn finish(
    transport: &mut impl BrokerTransport,
    owner: Owner,
    args: &Map<String, Value>,
) -> Result<ToolResult, String> {
    let id = tools::req_u64(args, "id", 1, i64::MAX as u64)?;
    let result = LogResult {
        ok: tools::opt_bool(args, "ok")?.ok_or("missing boolean parameter 'ok'")?,
        exit_code: tools::opt_i64(args, "exit_code", i32::MIN.into(), i32::MAX.into())?
            .and_then(|code| i32::try_from(code).ok()),
        message: tools::opt_str(args, "message", MAX_LOG_TEXT_BYTES)?
            .filter(|message| !message.trim().is_empty())
            .map(str::to_owned),
    };
    let entry = logged(
        transport,
        Request::LogFinish {
            owner,
            id: i64::try_from(id).map_err(|error| error.to_string())?,
            result,
        },
    )?;
    Ok(ToolResult::structured(
        format!("Logged the result of {}.", entry.id),
        super::picture::json_object(json!({ "id": entry.id })),
    ))
}

fn logged(
    transport: &mut impl BrokerTransport,
    request: Request,
) -> Result<sheprd_machine_broker_client::protocol::LogEntry, String> {
    match transport.call(request) {
        Ok(Reply::Logged { entry }) => Ok(entry),
        Ok(_) => Err("unexpected broker reply; nothing is known to be logged".into()),
        Err(error) => Err(error.message),
    }
}

/// MCP [`Handler`] that can write to the agent log and do nothing else.
pub struct LogHandler<T: BrokerTransport> {
    transport: T,
    owner: Owner,
    /// The computer the key is for, when it is another one.
    sent_from: Option<String>,
    reported: Option<OwnerContext>,
}

impl<T: BrokerTransport> LogHandler<T> {
    pub fn new(transport: T, mut owner: Owner, sent_from: Option<String>) -> Self {
        if owner.kind == OwnerKind::Human {
            owner.kind = OwnerKind::Agent;
        }
        Self {
            transport,
            owner,
            sent_from,
            reported: None,
        }
    }

    /// The agent as it names itself. Its ID stays that of the key or process.
    fn agent(&self, client: Option<&str>) -> Owner {
        let context = self
            .owner
            .context
            .as_deref()
            .or(self.reported.as_ref())
            .cloned();
        client
            .and_then(|name| Owner::new(self.owner.id.clone(), name, self.owner.kind).ok())
            .unwrap_or_else(|| self.owner.clone())
            .with_context(context)
    }
}

impl<T: BrokerTransport> Handler for LogHandler<T> {
    fn instructions(&mut self) -> Option<String> {
        Some(INSTRUCTIONS.into())
    }

    fn tools(&mut self) -> Vec<Tool> {
        catalog().into()
    }

    fn call(&mut self, call: Call) -> Result<ToolResult, UnknownTool> {
        match tools::opt_context(&call.arguments) {
            Ok(Some(context)) => self.reported = Some(context),
            Ok(None) => {}
            Err(message) => return Ok(ToolResult::error(message)),
        }
        let owner = self.agent(call.client.as_ref().map(|client| client.name.as_str()));
        match self::call(
            &mut self.transport,
            owner,
            self.sent_from.as_deref(),
            &call.name,
            &call.arguments,
        ) {
            Some(result) => Ok(result.unwrap_or_else(ToolResult::error)),
            None => Err(UnknownTool),
        }
    }
}

/// Runs a stdio MCP server with only the log tools.
pub fn serve_log_stdio<R, W, T>(
    input: R,
    output: W,
    handler: LogHandler<T>,
) -> sheprd_mcp::Result<()>
where
    R: BufRead + Send + 'static,
    W: Write + Send + 'static,
    T: BrokerTransport,
{
    sheprd_mcp::serve(server_info(), input, output, handler)
}

#[cfg(test)]
mod tests;
