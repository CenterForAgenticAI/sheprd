//! What a person pastes into an agent so that it sets itself up: the MCP server
//! to add, a first call that shows it works, and a rule to keep.
//!
//! This one is for the virtual machines. The agent log's is in
//! [`crate::agent_log::prompt`].

use sheprd_machine_broker_client::paths;
use std::path::Path;

/// How an agent on this computer reaches the machines.
pub enum Server<'a> {
    /// It starts this program, and needs no key.
    Program { program: &'a str, socket: &'a Path },
    /// It uses a running broker's address, with a key of its own.
    Address { url: &'a str, key: &'a str },
}

/// The whole prompt for an agent that is to use the machines.
pub fn machines(server: &Server<'_>) -> String {
    let settings = match server {
        Server::Program { program, socket } => stdio(program, &["mcp"], unusual(socket)),
        Server::Address { url, key } => http(url, key, "The key lets you use my virtual machines."),
    };
    Prompt {
        task: "Set up Sheprd VM, which gives you virtual machines to work in, then try it.",
        tool: "vm_list",
        name: "sheprd-vm",
        settings,
        first: "Call vm_list and vm_images, and tell me what there is. Do not claim or start a machine yet.
   If it cannot reach the broker, ask me to open Sheprd VM.",
        rule: RULE,
    }
    .text()
}

/// What the agent keeps doing afterwards.
const RULE: &str =
    "When a task needs a Mac or Linux desktop, or could harm this computer, offer to do it in a
Sheprd VM virtual machine. Claim one with vm_claim, naming your project and worktree, and call
vm_release when you are done. Before a sign-in, a password or a two-factor code, call
vm_pause_for_human and let me do it. If I take the machine over, call vm_wait until I hand it
back. If a call is refused, tell me instead of working around it.";

/// The parts that differ between one server and another.
pub(crate) struct Prompt<'a> {
    pub(crate) task: &'a str,
    /// A tool the agent only has once this is set up.
    pub(crate) tool: &'a str,
    /// What agents file the server under.
    pub(crate) name: &'a str,
    pub(crate) settings: String,
    /// The call that shows it works.
    pub(crate) first: &'a str,
    pub(crate) rule: &'a str,
}

impl Prompt<'_> {
    pub(crate) fn text(&self) -> String {
        let Self {
            task,
            tool,
            name,
            settings,
            first,
            rule,
        } = self;
        format!(
            "{task}

1. If you have the {tool} tool from a server with exactly the settings in step 2, key
   included, skip to step 4.
2. Add this MCP server to your own user-level settings, so it works in every project.
   If you have one named {name} with other settings, replace it: its key may no longer work.
   Keep my other servers as they are.
   name: {name}
{settings}3. If new tools only load after a restart, ask me to restart you and paste this again.
   Stop there.
4. {first}
5. Show me the rule below. If I agree, add it to your user-level instructions file.

{rule}
"
        )
    }
}

/// `socket`, unless a program started without one finds it by itself.
fn unusual(socket: &Path) -> Option<&Path> {
    (!paths::default_socket_path().is_ok_and(|usual| usual == socket)).then_some(socket)
}

pub(crate) fn stdio(program: &str, arguments: &[&str], socket: Option<&Path>) -> String {
    let mut arguments: Vec<String> = arguments.iter().map(|&word| word.to_owned()).collect();
    if let Some(socket) = socket {
        arguments.extend(["--socket".to_owned(), socket.to_string_lossy().into_owned()]);
    }
    let arguments = serde_json::to_string(&arguments).unwrap_or_default();
    format!("   type: stdio\n   command: {program}\n   arguments: {arguments}\n")
}

pub(crate) fn http(url: &str, key: &str, allows: &str) -> String {
    format!(
        "   type: HTTP (streamable)\n   URL: {url}\n   header: Authorization: Bearer {key}\n   {allows} Do not repeat it, or put it in a repository.\n"
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_program_needs_no_key_and_an_address_does() {
        let program = "/Applications/Sheprd VM.app/Contents/MacOS/sheprd-machine-broker";
        let usual = paths::default_socket_path().unwrap();
        let here = machines(&Server::Program {
            program,
            socket: &usual,
        });
        assert!(here.contains(&format!("command: {program}\n")));
        assert!(here.contains(r#"arguments: ["mcp"]"#));
        let other = machines(&Server::Program {
            program,
            socket: Path::new("/tmp/a b.sock"),
        });
        assert!(other.contains(r#"["mcp","--socket","/tmp/a b.sock"]"#));

        let keyed = machines(&Server::Address {
            url: "http://127.0.0.1:7475/mcp",
            key: "shvm_x",
        });
        assert!(keyed.contains("URL: http://127.0.0.1:7475/mcp\n"));
        assert!(keyed.contains("Authorization: Bearer shvm_x\n"));
        for prompt in [&here, &other] {
            assert!(!prompt.contains("Bearer"));
        }
        // One set up before may hold a key that was revoked since.
        assert!(keyed.contains("exactly the settings in step 2, key\n   included, skip"));
        assert!(keyed.contains("named sheprd-vm with other settings, replace it"));
        // A tool the agent is told to call must exist under that name.
        let known: Vec<String> = crate::mcp::tool_names();
        for word in here
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|word| word.starts_with("vm_"))
        {
            assert!(known.iter().any(|name| name == word), "{word}");
        }
    }
}
