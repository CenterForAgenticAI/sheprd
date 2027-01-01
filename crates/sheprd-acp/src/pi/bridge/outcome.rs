//! What a prompt's runs came to. pi can answer one prompt with several
//! low-level runs, retrying after an error or compacting a conversation that
//! no longer fits the model and trying again, so the prompt ends with how
//! the last answer stopped and the tokens of every run.

use acp::v1 as wire;
use serde_json::{Value, json};

use crate::harness::out;

#[derive(Debug, Default)]
pub(super) struct Outcome {
    /// Tokens read fresh, including those written to the cache.
    input: u64,
    cached: u64,
    output: u64,
    /// How the last answer stopped, and its error.
    stop: Option<String>,
    error: Option<String>,
    /// The session requested cancellation. A final answer may have won the race.
    cancelled: bool,
}

impl Outcome {
    /// Adds a run's `messages`, returning how its last answer stopped.
    pub(super) fn add(&mut self, messages: Option<&Value>) -> Option<&str> {
        let mut last = None;
        for message in messages
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("assistant"))
        {
            let count = |key: &str| {
                message
                    .pointer(&format!("/usage/{key}"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            self.input += count("input") + count("cacheWrite");
            self.cached += count("cacheRead");
            self.output += count("output");
            last = Some(message);
        }
        if let Some(message) = last {
            let text = |key: &str| message.get(key).and_then(Value::as_str).map(str::to_owned);
            self.stop = text("stopReason");
            self.error = text("errorMessage");
        }
        last.and(self.stop.as_deref())
    }

    /// The error the last answer stopped with.
    pub(super) fn error(&self) -> Option<&str> {
        (self.stop.as_deref() == Some("error"))
            .then(|| self.error.as_deref().unwrap_or("pi stopped with an error."))
    }

    pub(super) fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// The prompt's answer.
    pub(super) fn reply(&self) -> Result<Value, wire::Error> {
        let stop = match self.stop.as_deref() {
            Some("stop") => wire::StopReason::EndTurn,
            _ if self.cancelled => wire::StopReason::Cancelled,
            Some("aborted") => wire::StopReason::Cancelled,
            Some("length") => wire::StopReason::MaxTokens,
            Some("error") => return Err(out::failure(self.error().unwrap_or_default())),
            _ => wire::StopReason::EndTurn,
        };
        let mut response = out::to_value(&wire::PromptResponse::new(stop))?;
        response["usage"] = json!({
            "inputTokens": self.input,
            "cachedReadTokens": self.cached,
            "outputTokens": self.output,
            "totalTokens": self.input + self.cached + self.output,
        });
        Ok(response)
    }
}
