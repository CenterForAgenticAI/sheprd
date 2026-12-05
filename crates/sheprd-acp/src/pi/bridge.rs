//! The translation between the session's ACP and pi's RPC mode, free of
//! threads and pipes.

use std::{
    collections::{HashMap, HashSet},
    io::Read,
    time::Instant,
};

use acp::v1 as wire;
use serde_json::{Value, json};

use super::tools;
use crate::harness::{Out, Translator, out, steer as steering, streaming::Streams};
use crate::rpc::Inbound;

mod outcome;
mod steer;

const MODEL: &str = "model";
const THINKING: &str = "thinking";
/// pi's thinking levels, for a model that reasons.
const LEVELS: [&str; 6] = ["off", "minimal", "low", "medium", "high", "xhigh"];
/// Models kept from pi's list, so a long list cannot grow the session.
const MAX_MODELS: usize = 64;
/// Finished calls remembered per prompt, to refuse a replayed event.
const MAX_FINISHED: usize = 2000;

/// What a command sent to pi is waiting for.
#[derive(Debug)]
enum Pending {
    State,
    Models,
    Commands,
    Prompt,
    Stats,
    /// A model or thinking change, answering the session's request.
    Setting {
        acp: wire::RequestId,
        setting: &'static str,
        value: String,
    },
    Abort,
    /// A `steer`, answering the session's steered prompt `prompt`.
    Steer {
        acp: wire::RequestId,
        prompt: uuid::Uuid,
    },
    ClearQueue,
}

/// A dialog an extension opened, waiting for its answer.
#[derive(Debug)]
struct Dialog {
    id: String,
    /// `select` answers with its option's text; `confirm` with yes or no.
    confirm: bool,
    options: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Bridge {
    /// pi's commands, held until the session is open.
    commands: Option<Value>,
    dialogs: HashMap<i64, Dialog>,
    /// Calls running now, by id, with their tool's name.
    calls: HashMap<String, String>,
    /// Calls of this prompt that ended, so a replay cannot reopen one.
    finished: HashSet<String>,
    /// The message pi is streaming, numbered as pi gives messages no id.
    message: u64,
    model: Option<String>,
    models: Option<Vec<(String, String, bool)>>,
    next_id: u64,
    next_request: i64,
    /// The session is open, so updates name it.
    open: bool,
    opening: Option<wire::RequestId>,
    pending: HashMap<String, Pending>,
    prompt: Option<wire::RequestId>,
    session: String,
    /// A run ended while pi may go on with the prompt, retrying, compacting
    /// or taking queued prompts, so the prompt waits for pi to settle.
    held: bool,
    /// When a held run stops waiting for a pi not yet heard to settle.
    held_until: Option<Instant>,
    /// What the prompt's runs came to so far.
    outcome: outcome::Outcome,
    /// pi says when it settles, so a prompt ends when pi has no more work
    /// of its own rather than with each run.
    settles: bool,
    /// The `get_state` answer, kept until the models are in too.
    state: Option<Value>,
    /// Prompts sent to pi's steering queue, oldest first.
    steers: Vec<steer::Steering>,
    thinking: Option<String>,
    tool_output: Streams<tools::Progress>,
    /// pi's steering queue, as it last listed it.
    waiting: Vec<String>,
}

impl Translator for Bridge {
    fn next_tick(&self) -> Option<Instant> {
        [self.tool_output.next_tick(), self.held_until]
            .into_iter()
            .flatten()
            .min()
    }

    fn tick(&mut self) -> Vec<Out> {
        let session = &self.session;
        let mut outs = self
            .tool_output
            .flush(|id, progress| partial(session, id, progress));
        outs.extend(self.waited());
        outs
    }

    fn start(&mut self) -> Vec<Out> {
        vec![
            self.command(json!({"type": "get_state"}), Pending::State),
            self.command(json!({"type": "get_available_models"}), Pending::Models),
            self.command(json!({"type": "get_commands"}), Pending::Commands),
        ]
    }

    fn on_session(&mut self, inbound: Inbound) -> Vec<Out> {
        match inbound {
            Inbound::Request { id, method, params } => self.request(id, &method, params),
            Inbound::Notification { method, .. } if method == "session/cancel" => {
                if self.prompt.is_none() {
                    return Vec::new();
                }
                self.outcome.cancel();
                vec![self.command(json!({"type": "abort"}), Pending::Abort)]
            }
            Inbound::Response { id, result } => {
                let wire::RequestId::Number(id) = id else {
                    return Vec::new();
                };
                let Some(dialog) = self.dialogs.remove(&id) else {
                    return Vec::new();
                };
                let chosen = out::selected(&result);
                let reply = match (dialog.confirm, chosen) {
                    (true, Some(option)) => json!({"confirmed": option == "yes"}),
                    (false, Some(option)) => match option
                        .strip_prefix("option-")
                        .and_then(|index| index.parse::<usize>().ok())
                        .and_then(|index| dialog.options.get(index))
                    {
                        Some(value) => json!({"value": value}),
                        None => json!({"cancelled": true}),
                    },
                    (_, None) => json!({"cancelled": true}),
                };
                let mut reply = reply;
                reply["type"] = json!("extension_ui_response");
                reply["id"] = json!(dialog.id);
                vec![Out::Harness(reply)]
            }
            Inbound::Notification { .. } | Inbound::Closed(_) => Vec::new(),
        }
    }

    fn on_harness(&mut self, message: &Value) -> Vec<Out> {
        match message.get("type").and_then(Value::as_str) {
            Some("response") => self.response(message),
            Some("extension_ui_request") => self.dialog(message),
            Some(kind) => self.event(kind, message),
            None => Vec::new(),
        }
    }

    fn read_long(line: &mut dyn Read) -> Option<Value> {
        super::long::read(line)
    }
}

impl Bridge {
    fn command(&mut self, mut command: Value, pending: Pending) -> Out {
        self.next_id += 1;
        let id = format!("herdr-{}", self.next_id);
        command["id"] = json!(id);
        self.pending.insert(id, pending);
        Out::Harness(command)
    }

    fn request(&mut self, id: wire::RequestId, method: &str, params: Value) -> Vec<Out> {
        match method {
            "initialize" => vec![out::reply(id, out::initialized())],
            "session/new" | "session/load" => {
                // A loaded session keeps the id the session asked for, which
                // pi accepts shortened.
                if let Some(loaded) = params.get("sessionId").and_then(Value::as_str) {
                    loaded.clone_into(&mut self.session);
                }
                self.opening = Some(id);
                self.opened()
            }
            "session/prompt" => self.prompt(id, params),
            steering::METHOD => self.steer(id, params),
            "session/set_config_option" => {
                let Some((setting, value)) = out::chosen(params) else {
                    return vec![out::reply(id, Err(wire::Error::invalid_params()))];
                };
                match setting.as_str() {
                    MODEL => {
                        let Some((provider, model)) = value.split_once('/') else {
                            return vec![out::reply(id, Err(wire::Error::invalid_params()))];
                        };
                        let command =
                            json!({"type": "set_model", "provider": provider, "modelId": model});
                        vec![self.command(
                            command,
                            Pending::Setting {
                                acp: id,
                                setting: MODEL,
                                value,
                            },
                        )]
                    }
                    THINKING if LEVELS.contains(&value.as_str()) => {
                        let command = json!({"type": "set_thinking_level", "level": value});
                        vec![self.command(
                            command,
                            Pending::Setting {
                                acp: id,
                                setting: THINKING,
                                value,
                            },
                        )]
                    }
                    _ => vec![out::reply(id, Err(wire::Error::invalid_params()))],
                }
            }
            _ => vec![out::reply(id, Err(wire::Error::method_not_found()))],
        }
    }

    /// Answers the session's opening once pi's state and models are in.
    fn opened(&mut self) -> Vec<Out> {
        let (Some(state), Some(_)) = (&self.state, &self.models) else {
            return Vec::new();
        };
        let Some(id) = self.opening.take() else {
            return Vec::new();
        };
        if self.session.is_empty() {
            self.session = state
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
        }
        self.open = true;
        let mut outs = vec![out::reply(
            id,
            out::opened(&self.session, None, &self.options()),
        )];
        if let Some(commands) = self.commands.take() {
            outs.extend(self.commands(Some(&commands)));
        }
        outs
    }

    fn options(&self) -> Vec<wire::SessionConfigOption> {
        let mut options = Vec::new();
        let models = self.models.as_deref().unwrap_or_default();
        // pi names its model "unknown" until a provider is set up.
        if let Some(model) = self.model.as_ref().filter(|_| !models.is_empty()) {
            options.push(out::select(
                MODEL,
                "Model",
                wire::SessionConfigOptionCategory::Model,
                model,
                models
                    .iter()
                    .map(|(id, name, _)| (id.clone(), name.clone(), None)),
            ));
        }
        let reasons = models
            .iter()
            .any(|(id, _, reasons)| Some(id) == self.model.as_ref() && *reasons);
        if let (true, Some(level)) = (reasons, &self.thinking) {
            options.push(out::select(
                THINKING,
                "Thinking",
                wire::SessionConfigOptionCategory::ThoughtLevel,
                level,
                LEVELS
                    .iter()
                    .map(|level| ((*level).to_owned(), capitalized(level), None)),
            ));
        }
        options
    }

    fn prompt(&mut self, id: wire::RequestId, params: Value) -> Vec<Out> {
        let Ok(request) = serde_json::from_value::<wire::PromptRequest>(params) else {
            return vec![out::reply(id, Err(wire::Error::invalid_params()))];
        };
        if self.prompt.is_some() {
            return vec![out::reply(
                id,
                Err(out::failure("A turn is already running.")),
            )];
        }
        let (text, images) = message(&request.prompt);
        self.calls.clear();
        self.finished.clear();
        self.tool_output.clear();
        self.outcome = outcome::Outcome::default();
        self.prompt = Some(id);
        // pi may still be busy with work of its own, such as recovering from
        // an error after the last prompt ended: it then takes the prompt
        // once that work is done rather than refusing it.
        let mut command =
            json!({"type": "prompt", "message": text, "streamingBehavior": "followUp"});
        if !images.is_empty() {
            command["images"] = Value::Array(images);
        }
        vec![self.command(command, Pending::Prompt)]
    }

    fn response(&mut self, message: &Value) -> Vec<Out> {
        let Some(pending) = message
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| self.pending.remove(id))
        else {
            return Vec::new();
        };
        let data = message.get("data").cloned().unwrap_or(Value::Null);
        let failed = (message.get("success") != Some(&Value::Bool(true))).then(|| {
            message
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("pi refused the command.")
                .to_owned()
        });
        match pending {
            Pending::State => {
                self.model = model_id(data.get("model"));
                self.thinking = data
                    .get("thinkingLevel")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                self.state = Some(data);
                self.opened()
            }
            Pending::Models => {
                let models = data
                    .get("models")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|model| {
                        let id = model_id(Some(model))?;
                        let name = model
                            .get("name")
                            .and_then(Value::as_str)
                            .map_or_else(|| id.clone(), str::to_owned);
                        let reasons = model.get("reasoning") == Some(&Value::Bool(true));
                        Some((id, name, reasons))
                    })
                    .take(MAX_MODELS)
                    .collect();
                self.models = Some(models);
                self.opened()
            }
            Pending::Commands => {
                let commands = data.get("commands").cloned().unwrap_or(Value::Null);
                if self.open {
                    self.commands(Some(&commands))
                } else {
                    self.commands = Some(commands);
                    Vec::new()
                }
            }
            Pending::Prompt => match (failed, self.prompt.take()) {
                (Some(error), Some(id)) => {
                    self.calls.clear();
                    self.tool_output.clear();
                    vec![out::reply(id, Err(prompt_refused(&error)))]
                }
                (None, prompt) => {
                    self.prompt = prompt;
                    // An input handler or extension command took it, so no
                    // run answers it.
                    if data.get("disposition").and_then(Value::as_str) == Some("handled") {
                        return self.finished();
                    }
                    // Accepted or queued: the turn ends with its run.
                    Vec::new()
                }
                (Some(_), None) => Vec::new(),
            },
            Pending::Stats => self.stats(&data),
            Pending::Setting {
                acp,
                setting,
                value,
            } => {
                if let Some(error) = failed {
                    return vec![out::reply(acp, Err(out::failure(error)))];
                }
                if setting == MODEL {
                    self.model = model_id(Some(&data)).or(Some(value));
                } else {
                    self.thinking = Some(value);
                }
                vec![out::reply(
                    acp,
                    Ok(json!({"configOptions": self.options()})),
                )]
            }
            Pending::Steer { acp, prompt } => self.steer_answered(acp, prompt, failed, &data),
            Pending::Abort | Pending::ClearQueue => Vec::new(),
        }
    }

    fn commands(&self, commands: Option<&Value>) -> Vec<Out> {
        let commands = commands
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|command| {
                let text = |key: &str| command.get(key).and_then(Value::as_str);
                Some(wire::AvailableCommand::new(
                    text("name")?,
                    text("description").unwrap_or_default(),
                ))
            })
            .collect();
        vec![out::update(
            &self.session,
            wire::SessionUpdate::AvailableCommandsUpdate(wire::AvailableCommandsUpdate::new(
                commands,
            )),
        )]
    }

    fn event(&mut self, kind: &str, message: &Value) -> Vec<Out> {
        let session = self.session.clone();
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        match kind {
            "message_start"
                if message.pointer("/message/role").and_then(Value::as_str)
                    == Some("assistant") =>
            {
                self.message += 1;
                Vec::new()
            }
            "message_update" => {
                let event = message.get("assistantMessageEvent").unwrap_or(&Value::Null);
                let thought = match event.get("type").and_then(Value::as_str) {
                    Some("text_delta") => false,
                    Some("thinking_delta") => true,
                    _ => return Vec::new(),
                };
                let Some(delta) = event
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|delta| !delta.is_empty())
                else {
                    return Vec::new();
                };
                let id = format!("pi-{}", self.message);
                vec![out::chunk(&session, thought, delta, Some(&id))]
            }
            "tool_execution_start" => {
                let (Some(id), Some(name)) = (text("toolCallId"), text("toolName")) else {
                    return Vec::new();
                };
                if self.calls.contains_key(id) || self.finished.contains(id) {
                    return Vec::new();
                }
                self.calls.insert(id.to_owned(), name.to_owned());
                let args = message.get("args").unwrap_or(&Value::Null);
                // Past the cap a call still shows its start and its end.
                self.tool_output
                    .insert(id, tools::Progress::new(name, args));
                vec![out::update(
                    &session,
                    wire::SessionUpdate::ToolCall(tools::call(id, name, args)),
                )]
            }
            "tool_execution_update" => {
                let (Some(id), Some(name), Some(result)) = (
                    text("toolCallId"),
                    text("toolName"),
                    message.get("partialResult"),
                ) else {
                    return Vec::new();
                };
                if self.calls.get(id).map(String::as_str) != Some(name) {
                    return Vec::new();
                }
                self.tool_output
                    .update(
                        id,
                        Instant::now(),
                        |progress| progress.replace(result),
                        |id, progress| partial(&session, id, progress),
                    )
                    .into_iter()
                    .collect()
            }
            "tool_execution_end" => {
                let Some(id) = text("toolCallId") else {
                    return Vec::new();
                };
                let Some(name) = self
                    .calls
                    .get(id)
                    .filter(|name| text("toolName").is_none_or(|reported| reported == *name))
                    .cloned()
                else {
                    return Vec::new();
                };
                self.calls.remove(id);
                if self.finished.len() < MAX_FINISHED {
                    self.finished.insert(id.to_owned());
                }
                let failed = message.get("isError") == Some(&Value::Bool(true));
                let result = message.get("result").unwrap_or(&Value::Null);
                let fields = self.tool_output.remove(id).map_or_else(
                    || tools::finished(&name, result, failed),
                    |progress| progress.finish(&name, result, failed),
                );
                vec![out::update(
                    &session,
                    wire::SessionUpdate::ToolCallUpdate(wire::ToolCallUpdate::new(
                        id.to_owned(),
                        fields,
                    )),
                )]
            }
            "agent_end" => self.run_ended(message),
            "agent_start" => self.run_started(),
            "agent_settled" => self.settled(),
            "queue_update" => self.queue_changed(message),
            "compaction_start" => self.compacting(message),
            "compaction_end" => self.compacted(message),
            "auto_retry_start" => {
                self.run_started();
                vec![out::notice(
                    &session,
                    wire::NoticeSeverity::Warning,
                    format!(
                        "Retrying after an error: {}",
                        text("errorMessage").unwrap_or("unknown")
                    ),
                )]
            }
            "extension_error" => text("error")
                .map(|error| out::notice(&session, wire::NoticeSeverity::Error, error))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A run ended: the prompt ends with it, unless pi may go on with it.
    /// A pi heard to settle says when it has no more work of its own; one
    /// not yet heard is waited for only when it may retry, recover or take
    /// queued prompts.
    fn run_ended(&mut self, event: &Value) -> Vec<Out> {
        if self.prompt.is_none() {
            return Vec::new();
        }
        let stop = self.outcome.add(event.get("messages"));
        let aborted = stop == Some("aborted");
        let goes_on = self.settles
            || matches!(stop, Some("error" | "length"))
            || event.get("willRetry") == Some(&Value::Bool(true));
        let mut outs = self.give_back_unless_held(aborted, goes_on);
        if !self.held {
            outs.extend(self.finished());
        }
        outs
    }

    /// pi began compacting the conversation. One that no longer fits the
    /// model is compacted to retry the prompt, which goes on.
    fn compacting(&mut self, event: &Value) -> Vec<Out> {
        if event.get("reason").and_then(Value::as_str) != Some("overflow") {
            return Vec::new();
        }
        self.run_started();
        let text = match self.outcome.error().filter(|_| self.prompt.is_some()) {
            Some(error) => format!("pi is compacting the conversation to retry after: {error}"),
            None => "pi is compacting the conversation to fit the model.".to_owned(),
        };
        vec![out::notice(
            &self.session,
            wire::NoticeSeverity::Warning,
            text,
        )]
    }

    /// pi finished compacting, retrying the prompt when the conversation
    /// had overflowed.
    fn compacted(&mut self, event: &Value) -> Vec<Out> {
        let retries = event.get("willRetry") == Some(&Value::Bool(true));
        if !retries {
            self.may_stop();
        }
        let text = |key: &str| event.get(key).and_then(Value::as_str);
        let (severity, note) = if event.get("result").is_some_and(|result| !result.is_null()) {
            let note = if retries {
                "pi compacted the conversation and is retrying."
            } else {
                "pi compacted the conversation."
            };
            (wire::NoticeSeverity::Info, note.to_owned())
        } else if let Some(error) = text("errorMessage") {
            (
                wire::NoticeSeverity::Warning,
                format!("pi could not compact the conversation: {error}"),
            )
        } else {
            return Vec::new();
        };
        vec![out::notice(&self.session, severity, note)]
    }

    /// Ends the prompt from how pi's last answer stopped, and asks for the
    /// session's usage.
    fn finished(&mut self) -> Vec<Out> {
        let Some(id) = self.prompt.take() else {
            return Vec::new();
        };
        let mut outs = self.tick();
        self.calls.clear();
        self.tool_output.clear();
        let reply = std::mem::take(&mut self.outcome).reply();
        outs.push(out::reply(id, reply));
        outs.push(self.command(json!({"type": "get_session_stats"}), Pending::Stats));
        outs
    }

    fn stats(&self, data: &Value) -> Vec<Out> {
        let Some(size) = data
            .pointer("/contextUsage/contextWindow")
            .and_then(Value::as_u64)
        else {
            return Vec::new();
        };
        let used = data
            .pointer("/contextUsage/tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut usage = wire::UsageUpdate::new(used, size);
        if let Some(cost) = data.get("cost").and_then(Value::as_f64) {
            usage = usage.cost(Some(wire::Cost::new(cost, "USD")));
        }
        vec![out::update(
            &self.session,
            wire::SessionUpdate::UsageUpdate(usage),
        )]
    }

    /// An extension's question as a permission request; its notes as notices.
    fn dialog(&mut self, message: &Value) -> Vec<Out> {
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        let Some(id) = text("id") else {
            return Vec::new();
        };
        let title = text("title").unwrap_or("pi asks").to_owned();
        let (confirm, options) = match text("method") {
            Some("confirm") => (true, Vec::new()),
            Some("select") => (
                false,
                message
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            ),
            Some("notify") => {
                return text("message")
                    .map(|note| out::notice(&self.session, wire::NoticeSeverity::Info, note))
                    .into_iter()
                    .collect();
            }
            // Free text has no place in a permission request.
            Some("input" | "editor") => {
                return vec![Out::Harness(
                    json!({"type": "extension_ui_response", "id": id, "cancelled": true}),
                )];
            }
            _ => return Vec::new(),
        };
        let offered: Vec<wire::PermissionOption> = if confirm {
            vec![
                out::manual(wire::PermissionOption::new(
                    "yes",
                    "Yes",
                    wire::PermissionOptionKind::AllowOnce,
                )),
                wire::PermissionOption::new("no", "No", wire::PermissionOptionKind::RejectOnce),
            ]
        } else {
            options
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    out::manual(wire::PermissionOption::new(
                        format!("option-{index}"),
                        option.clone(),
                        wire::PermissionOptionKind::AllowOnce,
                    ))
                })
                .collect()
        };
        self.next_request += 1;
        self.dialogs.insert(
            self.next_request,
            Dialog {
                id: id.to_owned(),
                confirm,
                options,
            },
        );
        let fields = wire::ToolCallUpdateFields::new().title(Some(title));
        let request = wire::RequestPermissionRequest::new(
            self.session.clone(),
            wire::ToolCallUpdate::new(format!("pi-dialog-{id}"), fields),
            offered,
        );
        vec![out::ask(
            self.next_request,
            "session/request_permission",
            &request,
        )]
    }
}

/// A pi model's `provider/id`.
/// A running call's live preview, as an update of its card.
fn partial(session: &str, id: &str, progress: &tools::Progress) -> Out {
    out::update(
        session,
        wire::SessionUpdate::ToolCallUpdate(wire::ToolCallUpdate::new(
            id.to_owned(),
            progress.fields(),
        )),
    )
}

/// An ACP prompt as pi's message text and pictures; pi reads a file named
/// with `@`.
fn message(prompt: &[wire::ContentBlock]) -> (String, Vec<Value>) {
    let mut text = Vec::new();
    let mut images = Vec::new();
    for block in prompt {
        match block {
            wire::ContentBlock::Text(content) => text.push(content.text.clone()),
            wire::ContentBlock::Image(image) => images.push(json!({
                "type": "image", "data": image.data, "mimeType": image.mime_type,
            })),
            wire::ContentBlock::Resource(resource) => {
                if let wire::EmbeddedResourceResource::TextResourceContents(file) =
                    &resource.resource
                {
                    text.push(out::embedded_file(&file.uri, &file.text));
                }
            }
            wire::ContentBlock::ResourceLink(link) => {
                text.push(format!("@{}", out::file_path(&link.uri)));
            }
            _ => {}
        }
    }
    (text.join("\n\n"), images)
}

fn model_id(model: Option<&Value>) -> Option<String> {
    let model = model?;
    let provider = model.get("provider")?.as_str()?;
    let id = model.get("id")?.as_str()?;
    Some(format!("{provider}/{id}"))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What pi says, before its advice, when the model has no key or login.
const NO_KEY: &str = "No API key found";

/// Why pi refused a prompt: signed out of the model's provider, or else
/// whatever it said. Its advice to use `/login` is left out, as a chat
/// cannot run it.
fn prompt_refused(error: &str) -> wire::Error {
    if error.starts_with(NO_KEY) {
        out::sign_in(error.lines().next().unwrap_or(NO_KEY).trim())
    } else {
        out::failure(error)
    }
}

#[cfg(test)]
mod tests;
