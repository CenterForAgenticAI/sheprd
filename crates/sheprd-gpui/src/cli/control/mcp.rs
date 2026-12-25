//! `sheprd mcp`: serve MCP on stdio, or print a client's configuration.

use super::{Args, CliError, unknown};
use crate::{
    cli::args::utf8,
    control::protocol::app::{McpAuth, McpSignIn},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpCommand {
    /// Speak MCP on standard input and output, for the client that started it.
    Serve,
    Gateway,
    Servers(Option<String>),
    Review {
        name: String,
        action: crate::control::protocol::app::McpAction,
    },
    /// What to paste into `client`'s settings, or every client's.
    Config {
        client: Option<McpClient>,
    },
}

/// MCP clients whose configuration `sheprd mcp config` prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpClient {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
}

impl McpClient {
    pub const ALL: &[Self] = &[
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Codex,
        Self::Cursor,
    ];

    /// The `--client` value and JSON key.
    pub const fn key(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
        }
    }

    /// Where the snippet goes, for a person.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code (run in a terminal)",
            Self::ClaudeDesktop => "Claude Desktop (claude_desktop_config.json)",
            Self::Codex => "Codex (~/.codex/config.toml)",
            Self::Cursor => "Cursor (~/.cursor/mcp.json)",
        }
    }
}

pub(super) fn mcp(args: &mut Args) -> Result<McpCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(McpCommand::Serve);
    };
    Ok(match verb.to_str() {
        Some("serve") => McpCommand::Serve,
        Some("gateway") => McpCommand::Gateway,
        Some("servers") => {
            use crate::control::protocol::app::McpAction;
            let op = args.required_text("operation")?;
            if op == "list" {
                return Ok(McpCommand::Servers(None));
            }
            if op == "status" {
                return Ok(McpCommand::Servers(args.optional_text()?));
            }
            let name = args.required_text("server name")?;
            if !sheprd_mcp::gateway::valid_name(&name) {
                return Err(CliError::InvalidValue("server name"));
            }
            let action = match op.as_str() {
                "add" => McpAction::Add {
                    sign_in: Box::new(sign_in(args)?),
                    target: target(args)?,
                    args: args
                        .trailing()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|arg| {
                            arg.into_string()
                                .map_err(|_| CliError::InvalidValue("command argument"))
                        })
                        .collect::<Result<_, _>>()?,
                },
                "enable" => McpAction::Enable,
                "disable" => McpAction::Disable,
                "remove" => McpAction::Remove,
                "sign-in" => McpAction::SignIn,
                "sign-out" => McpAction::SignOut,
                "share" => McpAction::Share,
                _ => return Err(CliError::InvalidValue("MCP server operation")),
            };
            if let McpAction::Add {
                target, sign_in, ..
            } = &action
                && !target.contains("://")
                && !sign_in.is_empty()
            {
                return Err(CliError::Conflicting(
                    "an executable",
                    "sign-in options, which are for a URL",
                ));
            }
            McpCommand::Review { name, action }
        }
        Some("config") => {
            let client = args
                .text_option("--client")?
                .map(|key| {
                    McpClient::ALL
                        .iter()
                        .copied()
                        .find(|client| client.key() == key)
                        .ok_or(CliError::InvalidValue(
                            "--client claude-code|claude-desktop|codex|cursor",
                        ))
                })
                .transpose()?;
            McpCommand::Config { client }
        }
        _ => return Err(unknown("mcp", verb)),
    })
}

/// What to add. A secret in the URL would end up in the shell's history and
/// the process list, so only its name is taken, with `--param`.
fn target(args: &mut Args) -> Result<String, CliError> {
    let target = args.required_text("URL or executable")?;
    let secret = target.contains("://")
        && url::Url::parse(&target).is_ok_and(|url| {
            url.query_pairs()
                .any(|(name, _)| sheprd_mcp::gateway::secret_param(&name))
        });
    if secret {
        return Err(CliError::InvalidValue(
            "URL: it holds a secret parameter. Name it with --param NAME and enter its value in Sheprd",
        ));
    }
    Ok(target)
}

/// The options that say how a URL signs in. None takes a secret.
fn sign_in(args: &mut Args) -> Result<McpSignIn, CliError> {
    const KEYS: &str = "--header or --param";
    let auth = args
        .text_option("--auth")?
        .map(|auth| {
            Ok(match auth.as_str() {
                "oauth" => McpAuth::Oauth,
                "bearer" => McpAuth::Bearer,
                "keys" => McpAuth::Keys,
                "client-credentials" => McpAuth::ClientCredentials,
                "none" => McpAuth::None,
                _ => {
                    return Err(CliError::InvalidValue(
                        "--auth oauth|bearer|keys|client-credentials|none",
                    ));
                }
            })
        })
        .transpose()?;
    let mut names = |flag, valid: fn(&str) -> bool| -> Result<Vec<String>, CliError> {
        let names = args
            .options(flag)?
            .into_iter()
            .map(utf8)
            .collect::<Result<Vec<_>, _>>()?;
        if names.len() > 16 || !names.iter().all(|name| valid(name)) {
            return Err(CliError::InvalidValue(flag));
        }
        Ok(names)
    };
    let headers = names("--header", sheprd_mcp::gateway::valid_header)?;
    // A `=` means a value came along, which must not be on a command line.
    let params = names("--param", |name| {
        name.len() <= 64 && name.bytes().all(|b| b.is_ascii_graphic() && b != b'=')
    })?;
    let client_id = args.text_option("--client-id")?;
    let scope = args.text_option("--scope")?;
    let callback_url = args.text_option("--callback-url")?;
    let has_keys = !headers.is_empty() || !params.is_empty();
    let auth = auth.or(has_keys.then_some(McpAuth::Keys));
    if has_keys && auth != Some(McpAuth::Keys) {
        return Err(CliError::Conflicting(KEYS, "another --auth than keys"));
    }
    let app = matches!(
        auth,
        None | Some(McpAuth::Oauth | McpAuth::ClientCredentials)
    );
    for (flag, given) in [
        ("--client-id", client_id.is_some()),
        ("--scope", scope.is_some()),
    ] {
        if given && !app {
            return Err(CliError::Conflicting(flag, "keys, bearer or no sign-in"));
        }
    }
    if callback_url.is_some() && !matches!(auth, None | Some(McpAuth::Oauth)) {
        return Err(CliError::Conflicting(
            "--callback-url",
            "another --auth than oauth",
        ));
    }
    Ok(McpSignIn {
        auth,
        headers,
        params,
        client_id,
        scope,
        callback_url,
    })
}
