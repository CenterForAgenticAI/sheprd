//! OpenCode's message parts, read from its database. The scan hands each one
//! over as `{ timestamp, role, model, tokens, part }`, with the tokens on the
//! message's first part only.
use super::{Out, Parser, field, int, string, text_of};
use crate::model::EventKind;
use serde_json::Value;

impl Parser {
    pub(super) fn opencode(&mut self, record: &Value, out: &mut Out<'_>) {
        if let Some(model) = field(record, "model") {
            self.meta.model = Some(model);
        }
        let tokens = &record["tokens"];
        self.meta.tokens_in += int(tokens, "input").max(0)
            + int(&tokens["cache"], "read").max(0)
            + int(&tokens["cache"], "write").max(0);
        self.meta.tokens_out += int(tokens, "output").max(0);
        let part = &record["part"];
        let text = string(part, "text").unwrap_or_default();
        match (string(part, "type"), string(record, "role")) {
            // Text OpenCode added itself, such as an attached file's content.
            (Some("text"), Some("user")) if part["synthetic"] == true => {}
            (Some("text"), Some("user")) => {
                self.title_from(text, out.redactor);
                out.push(EventKind::User, None, text);
            }
            (Some("text"), _) => out.push(EventKind::Agent, None, text),
            (Some("reasoning"), _) => out.push(EventKind::Thinking, None, text),
            (Some("tool"), _) => {
                let (tool, state) = (string(part, "tool"), &part["state"]);
                out.push_tool_call(tool, &state["input"]);
                match string(state, "status") {
                    Some("completed") => out.push(
                        EventKind::ToolResult,
                        tool,
                        &text_of(&state["output"], out.redactor),
                    ),
                    Some("error") => out.push(
                        EventKind::Error,
                        tool,
                        string(state, "error").unwrap_or("The tool failed"),
                    ),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
