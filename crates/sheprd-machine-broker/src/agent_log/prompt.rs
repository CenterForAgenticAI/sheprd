//! What a person pastes into an agent so that it logs what it runs.

use crate::setup_prompt::{Prompt, http, stdio};
use sheprd_machine_broker_client::protocol::LogComputer;
use std::path::Path;

/// How an agent reaches the log.
pub enum Server<'a> {
    /// It runs on this computer, and starts this program.
    Here {
        program: &'a str,
        /// The broker's socket, when it is not the usual one.
        socket: Option<&'a str>,
    },
    /// It runs on another one, and uses the port kept open there.
    On {
        computer: &'a LogComputer,
        key: &'a str,
    },
}

/// The whole prompt. It holds a key only for another computer, and that key
/// can do nothing but write to the log.
pub fn setup(server: &Server<'_>) -> String {
    let (place, settings) = match server {
        Server::Here { program, socket } => (
            "on this computer".to_owned(),
            stdio(program, &["mcp", "--log-only"], socket.map(Path::new)),
        ),
        Server::On { computer, key } => (
            format!("from {}", computer.host),
            http(
                &format!("http://127.0.0.1:{}/mcp", computer.port),
                key,
                "The key only writes to this log.",
            ),
        ),
    };
    Prompt {
        task: &format!("Set up command logging to Sheprd VM {place}, then use it."),
        tool: "log_write",
        name: "sheprd-log",
        settings,
        first: "Call log_write with level \"info\" and message \"Logging is set up\". Tell me if it worked.",
        rule: RULE,
    }
    .text()
}

/// What the agent keeps doing afterwards.
pub const RULE: &str =
    "Before you run a command that deletes or overwrites files or data, or that changes a system
outside the project, on this computer or over SSH, call log_write with the exact command, the
host it runs on, why, and the task I gave you. Use level \"destructive\" if it deletes or
overwrites, and \"change\" otherwise. If log_write fails, ask me before you run the command.
When the command ends, call log_finish with how it went. Leave passwords and keys out.";

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_machine_broker_client::protocol::LogLink;

    #[test]
    fn here_it_needs_no_key_and_elsewhere_it_uses_the_port_there() {
        let here = setup(&Server::Here {
            program: "/Applications/Sheprd VM.app/Contents/MacOS/sheprd-machine-broker",
            socket: Some("/tmp/a b.sock"),
        });
        assert!(here.contains("command: /Applications/Sheprd VM.app/"));
        assert!(here.contains(r#"["mcp","--log-only","--socket","/tmp/a b.sock"]"#));
        assert!(!here.contains("Bearer"));

        let computer = LogComputer {
            host: "me@db-01".into(),
            port: 20_123,
            link: LogLink::Connecting,
        };
        let there = setup(&Server::On {
            computer: &computer,
            key: "shlg_x",
        });
        assert!(there.contains("from me@db-01"));
        assert!(there.contains("http://127.0.0.1:20123/mcp"));
        assert!(there.contains("Authorization: Bearer shlg_x"));
        for prompt in [here, there] {
            assert!(prompt.contains("log_write") && prompt.contains("log_finish"));
            assert!(prompt.contains(RULE));
        }
    }
}
