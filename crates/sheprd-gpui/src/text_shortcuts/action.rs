//! What picking a text shortcut does. Most send their text to the agent; one
//! whose text is a command as a shell shows it, `$ ` and then the command,
//! runs it and spends no tokens, as a `::next` suggestion ending in one does
//! ([`run_step`]).
//!
//! `$ sheprd chat new …` starts its chat from this window rather than a
//! shell, so it works beside a chat on any host, whether or not the `sheprd`
//! command there reaches this app.
//!
//! The command is kept as the shortcut's text, not in fields of its own: a
//! phone or a computer that predates this keeps it whole, and sends the
//! agent words it can act on.

use crate::cli::{
    LaunchMode, LaunchOptions,
    control::{BriefSource, ChatCommand, ControlCommand},
};
use sheprd_chat_protocol::{Agent, run_step};

/// What a command's text starts with.
const PROMPT: &str = "$ ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Send the text to the chat's agent.
    Send,
    /// Start another chat beside this one.
    Chat(NewChat),
    /// Run this command line where the chat runs.
    Run(String),
    /// A command holding characters that do not show as themselves, which
    /// could hide what it does: it neither runs nor reaches an agent.
    Refused,
}

/// The chat `sheprd chat new` starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NewChat {
    /// The agent, else the one of the chat it was picked in.
    pub(crate) agent: Option<Agent>,
    /// A model for this chat alone, else the agent's own.
    pub(crate) model: Option<String>,
    /// Its first prompt, else it waits for one.
    pub(crate) prompt: Option<String>,
    pub(crate) muted: bool,
}

impl Action {
    /// What picking a shortcut with `text` does.
    pub(crate) fn of(text: &str) -> Self {
        let Some(line) = text.trim().strip_prefix(PROMPT).map(str::trim) else {
            return Self::Send;
        };
        let chat = NewChat::parse(line);
        // Several lines that start no chat are a prompt, whatever they hold.
        if !sheprd_chat_protocol::shows_as_written(line) && (chat.is_some() || !line.contains('\n'))
        {
            return Self::Refused;
        }
        if let Some(chat) = chat {
            Self::Chat(chat)
        } else if run_step::valid_line(line) {
            Self::Run(line.to_owned())
        } else {
            Self::Send
        }
    }

    /// The text of the shortcut that does this; none for [`Self::Send`] and
    /// [`Self::Refused`], whose text is their own.
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Self::Send | Self::Refused => None,
            Self::Chat(chat) => Some(format!("{PROMPT}{}", chat.line())),
            Self::Run(line) => Some(format!("{PROMPT}{}", line.trim())),
        }
    }
}

impl NewChat {
    /// `line` when it is a plain `sheprd chat new` for a tab beside this
    /// chat. One that needs a shell, reads a file, or names a pane, space,
    /// or window is `None`, and runs as any command does.
    fn parse(line: &str) -> Option<Self> {
        let words = words(line)?;
        let (program, args) = words.split_first()?;
        if program != "sheprd" || args.first().map(String::as_str) != Some("chat") {
            return None;
        }
        let LaunchMode::Control(invocation) = LaunchOptions::parse(args).ok()?.mode else {
            return None;
        };
        if invocation.window.is_some() {
            return None;
        }
        let ControlCommand::Chat(ChatCommand::New {
            agent,
            pane: None,
            model,
            brief,
            no_push,
        }) = invocation.command
        else {
            return None;
        };
        let prompt = match brief {
            None => None,
            Some(BriefSource::Text(text)) => Some(text),
            Some(BriefSource::File(_)) => return None,
        };
        Some(Self {
            agent,
            model,
            prompt,
            muted: no_push,
        })
    }

    fn line(&self) -> String {
        let mut line = "sheprd chat new".to_owned();
        let mut push = |word: &str| {
            line.push(' ');
            line.push_str(word);
        };
        if let Some(agent) = self.agent {
            push(agent.name());
        }
        if let Some(model) = &self.model {
            push("--model");
            push(&quoted(model));
        }
        if self.muted {
            push("--no-push");
        }
        if let Some(prompt) = &self.prompt {
            push("--prompt");
            push(&sheprd_client::shell_quote(prompt));
        }
        line
    }
}

/// `word` as a shell reads it back, quoted only when it has to be.
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '/' | ':' | '_');
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        sheprd_client::shell_quote(word)
    }
}

/// `line` split as `sh` would, or `None` when only a shell can tell what it
/// says: an open quote, a variable, a pattern, or a second command.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\n' | '\r' => return None,
            c if c.is_whitespace() => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\' | '$' | '`') => word.push(c),
                            '\n' => {}
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => match chars.next()? {
                '\n' => {}
                c => word.get_or_insert_default().push(c),
            },
            '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '*' | '?' | '[' | ']' | '{'
            | '}' | '!' | '#' | '~' => return None,
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
