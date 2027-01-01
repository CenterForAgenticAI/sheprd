//! Antigravity's `brain/<id>/.system_generated/logs/transcript.jsonl` steps.
//! The conversation's title and folder are not in it: the scan takes them
//! from Antigravity's summary database.
use super::{Out, Parser, field, int, string, text_of};
use crate::model::EventKind;
use serde_json::Value;

/// What the person typed, without the context Antigravity adds around it.
fn request(text: &str) -> &str {
    text.split_once("<USER_REQUEST>")
        .map_or(text, |(_, rest)| {
            rest.split_once("</USER_REQUEST>")
                .map_or(rest, |(request, _)| request)
        })
        .trim()
}

impl Parser {
    pub(super) fn antigravity(&mut self, record: &Value, out: &mut Out<'_>) {
        let content = string(record, "content").unwrap_or_default();
        match (string(record, "type"), string(record, "source")) {
            (Some("USER_INPUT"), _) => {
                let text = request(content);
                self.title_from(text, out.redactor);
                out.push(EventKind::User, None, text);
            }
            (Some("PLANNER_RESPONSE"), _) => {
                if let Some(model) = field(record, "model") {
                    self.meta.model = Some(model);
                }
                self.meta.tokens_in += int(record, "input_tokens").max(0);
                self.meta.tokens_out += int(record, "output_tokens").max(0);
                if let Some(thinking) = string(record, "thinking") {
                    out.push(EventKind::Thinking, None, thinking);
                }
                out.push(EventKind::Agent, None, content);
                for call in record["tool_calls"].as_array().into_iter().flatten() {
                    out.push_tool_call(string(call, "name"), &call["args"]);
                }
            }
            // The system's own notes to the model are not the conversation.
            (Some("SYSTEM_MESSAGE"), _) | (_, Some("SYSTEM")) => {}
            (Some(_), Some("MODEL")) => match string(record, "error") {
                Some(error) => out.push(EventKind::Error, None, error),
                None => out.push(
                    EventKind::ToolResult,
                    None,
                    &text_of(&record["content"], out.redactor),
                ),
            },
            _ => {}
        }
    }
}
