//! Only the chat's own built-ins can advertise their tools without a
//! running server. Execution still goes through approved stdio calls.

use acp::v1::McpServerStdio;
use serde_json::Value;
use sheprd_mcp::Handler;

use crate::{rail_mcp, thread_mcp};

pub(super) fn listing(server: &McpServerStdio) -> Option<Vec<Value>> {
    if !server.env.is_empty()
        || server.meta.is_some()
        || server.command.as_os_str() != std::env::current_exe().ok()?.as_os_str()
    {
        return None;
    }
    let [_, _, raw] = server.args.as_slice() else {
        return None;
    };
    let tools = match server.name.as_str() {
        thread_mcp::NAME => {
            let id = raw.parse().ok()?;
            if server.args != thread_mcp::args(id) {
                return None;
            }
            thread_mcp::handler(id).ok()?.tools()
        }
        rail_mcp::NAME => {
            let id = raw.parse().ok()?;
            if server.args != rail_mcp::args(&id) {
                return None;
            }
            rail_mcp::handler(id).ok()?.tools()
        }
        _ => return None,
    };
    tools
        .into_iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::Server as Config;
    use acp::v1::{EnvVariable, McpServer};
    use anyhow::Context;
    use sheprd_chat_protocol::{EndpointId, thread::ThreadId};

    #[test]
    fn builtins_advertise_without_starting_a_child() -> anyhow::Result<()> {
        let thread = Config::thread(ThreadId::random())
            .context("thread server")?
            .acp();
        let rail = Config::rail(&EndpointId::random())
            .context("rail server")?
            .acp();
        for (config, expected) in [(thread, "thread_search"), (rail, "rail_list")] {
            let McpServer::Stdio(server) = config else {
                panic!("expected stdio")
            };
            let tools = listing(&server).context("trusted built-in")?;
            assert!(tools.iter().any(|tool| tool["name"] == expected));

            let mut external = server.clone();
            external.command = "/other/sheprd-acp".into();
            assert!(listing(&external).is_none());
            let mut with_env = server.clone();
            with_env.env.push(EnvVariable::new("HOME", "/other"));
            assert!(listing(&with_env).is_none());
            let mut other_args = server;
            other_args.args[1] = "--other".into();
            assert!(listing(&other_args).is_none());
        }
        Ok(())
    }
}
