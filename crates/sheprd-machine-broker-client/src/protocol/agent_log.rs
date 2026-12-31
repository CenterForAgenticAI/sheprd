//! What agents say they ran, on any computer.
//!
//! The broker keeps these words and shows them. It runs none of the commands
//! and checks nothing about them, so they are a claim, not a record.

use super::Owner;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// Longest reason, and longest report of how it went.
pub const MAX_LOG_TEXT_BYTES: usize = 1024;
/// Longest command.
pub const MAX_LOG_COMMAND_BYTES: usize = 4096;
/// Longest host, task, or folder.
pub const MAX_LOG_LABEL_BYTES: usize = 256;
/// Most entries returned in one reply.
pub const MAX_LOG_LIMIT: u32 = 1000;

/// What the agent says its command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Only reads, or is a note without a command.
    Info,
    /// Changes something that can be changed back.
    Change,
    /// Deletes or overwrites something.
    Destructive,
}

/// Something an agent is about to do, or a note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogNote {
    pub level: LogLevel,
    /// Why, in a sentence.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The computer the command runs on. Required with a command, as the agent
    /// may work over SSH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What the person asked for, the same for every entry of one job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

impl LogNote {
    pub fn validate(&self) -> Result<()> {
        text("message", &self.message, MAX_LOG_TEXT_BYTES)?;
        if let Some(command) = &self.command {
            text("command", command, MAX_LOG_COMMAND_BYTES)?;
            if self.host.is_none() {
                return Err(Error::InvalidLog(
                    "a command needs the host it runs on".into(),
                ));
            }
        }
        for (name, value) in [
            ("host", &self.host),
            ("folder", &self.folder),
            ("task", &self.task),
        ] {
            if let Some(value) = value {
                text(name, value, MAX_LOG_LABEL_BYTES)?;
                if value.chars().any(char::is_control) {
                    return Err(Error::InvalidLog(format!("{name} must be one line")));
                }
            }
        }
        Ok(())
    }
}

/// How the agent says it went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl LogResult {
    pub fn validate(&self) -> Result<()> {
        self.message.as_ref().map_or(Ok(()), |message| {
            text("message", message, MAX_LOG_TEXT_BYTES)
        })
    }
}

/// One line of the agent log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: i64,
    /// Unix milliseconds, by the broker's clock.
    pub at_ms: u64,
    pub owner: Owner,
    /// The computer it was sent from, when that is not this one. The broker
    /// knows this from the key, not from the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_from: Option<String>,
    pub note: LogNote,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<LogResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<u64>,
}

/// Which entries to return.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<u64>,
    /// Only this level and those above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<LogLevel>,
    /// Only entries older than this one, to read on where a reply stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Entries of the agent log, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLog {
    pub entries: Vec<LogEntry>,
    /// Whether older ones were left out for the limit.
    #[serde(default)]
    pub truncated: bool,
    /// Why nothing is being kept, when the log is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// Another computer whose agents reach the log over SSH.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogComputer {
    /// What `ssh` is given: a host, `user@host`, or a name in its settings.
    pub host: String,
    /// The port agents there use, on that computer's own loopback.
    pub port: u16,
    pub link: LogLink,
}

/// The SSH connection to a [`LogComputer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LogLink {
    Connecting,
    Connected,
    /// It failed, and is tried again after a while.
    Failed {
        reason: String,
    },
}

/// Refuses what `ssh` could read as an option, or that is not one word.
pub fn validate_ssh_host(host: &str) -> Result<()> {
    if host.is_empty()
        || host.len() > super::MAX_OWNER_BYTES
        || host.starts_with('-')
        || host
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "'\"`$;&|<>\\".contains(c))
    {
        return Err(Error::InvalidLog(
            "enter one SSH host, such as server or me@server".into(),
        ));
    }
    Ok(())
}

fn text(name: &str, value: &str, limit: usize) -> Result<()> {
    let problem = if value.trim().is_empty() {
        "must not be empty".to_owned()
    } else if value.len() > limit {
        format!("exceeds {limit} bytes")
    } else if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        "must not contain control characters".to_owned()
    } else {
        return Ok(());
    };
    Err(Error::InvalidLog(format!("{name} {problem}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn note() -> LogNote {
        LogNote {
            level: LogLevel::Destructive,
            message: "Reset the build folder".into(),
            command: Some("rm -rf target".into()),
            host: Some("db-01".into()),
            folder: None,
            task: None,
        }
    }

    #[test]
    fn a_command_says_where_it_runs() {
        assert!(note().validate().is_ok());
        let nowhere = LogNote {
            host: None,
            ..note()
        };
        assert!(nowhere.validate().is_err());
        let words = LogNote {
            command: None,
            ..nowhere
        };
        assert!(words.validate().is_ok());
    }

    #[test]
    fn long_empty_and_escape_laden_text_is_refused() {
        for command in [
            "",
            "  ",
            "ls \u{1b}[2J",
            &"x".repeat(MAX_LOG_COMMAND_BYTES + 1),
        ] {
            let bad = LogNote {
                command: Some(command.into()),
                ..note()
            };
            assert!(bad.validate().is_err(), "{command:?}");
        }
        let lines = LogNote {
            command: Some("for f in *; do\n\trm \"$f\"\ndone".into()),
            ..note()
        };
        assert!(lines.validate().is_ok());
        let two = LogNote {
            host: Some("a\nb".into()),
            ..note()
        };
        assert!(two.validate().is_err());
    }

    #[test]
    fn an_ssh_host_is_one_word_and_never_an_option() {
        for good in ["db-01", "me@db-01.example.com", "fe80::1"] {
            assert!(validate_ssh_host(good).is_ok(), "{good}");
        }
        for bad in ["", "-oProxyCommand=x", "a b", "a;b", "$(x)", "a\n"] {
            assert!(validate_ssh_host(bad).is_err(), "{bad:?}");
        }
    }
}
