//! How each coding agent is found, installed, and signed in to on a host.
//! The agents are the ones a new cloud device can install
//! (`cloud_setup::Agent`), so both features offer the same list.
//!
//! An agent installs with mise when the host has mise and mise can install
//! it, else with its own installer or npm. Claude Code always uses its own
//! installer, which is the build Anthropic supports. A sign-in check
//! reads only whether a credential file or key exists, never what it holds.

use super::plan::{Method, Need};
use crate::cloud_setup::Agent;

/// What a host has for installing tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tools {
    pub(crate) mise: bool,
    pub(crate) npm: bool,
    pub(crate) curl: bool,
    pub(crate) git: bool,
}

/// The program that shows the agent is installed.
pub(crate) fn program(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",     // i18n: data
        Agent::Codex => "codex",       // i18n: data
        Agent::Gemini => "gemini",     // i18n: data
        Agent::OpenCode => "opencode", // i18n: data
    }
}

/// The npm package that holds the agent, for npm and mise's npm backend.
fn package(agent: Agent) -> Option<&'static str> {
    match agent {
        Agent::Claude => None,
        Agent::Codex => Some("@openai/codex"), // i18n: data
        Agent::Gemini => Some("@google/gemini-cli"), // i18n: data
        Agent::OpenCode => Some("opencode-ai"), // i18n: data
    }
}

/// Whether the agent has an installer of its own, fetched with curl.
fn own_installer(agent: Agent) -> bool {
    matches!(agent, Agent::Claude | Agent::OpenCode)
}

/// How `agent` installs on a host with `tools`, or what it lacks.
pub(crate) fn method(agent: Agent, tools: Tools) -> Result<Method, Need> {
    if agent == Agent::Claude {
        return if tools.curl {
            Ok(Method::Installer)
        } else {
            Err(Need::Curl)
        };
    }
    if tools.mise && package(agent).is_some() {
        return Ok(Method::Mise);
    }
    if own_installer(agent) && tools.curl {
        return Ok(Method::Installer);
    }
    if tools.npm && package(agent).is_some() {
        return Ok(Method::Npm);
    }
    Err(if own_installer(agent) {
        Need::Curl
    } else {
        Need::NodeOrMise
    })
}

/// The script that installs `agent` with `method`, unless it is there.
/// An installer is downloaded before it runs: `curl | bash` succeeds when
/// the download fails, as `cloud_setup::agents` explains.
pub(crate) fn install_script(agent: Agent, method: Method) -> Option<String> {
    let program = program(agent);
    let body = match (method, agent) {
        (Method::Installer, Agent::Claude) => {
            // i18n: data
            "installer=$(curl -fsSL https://claude.ai/install.sh)\nprintf '%s\\n' \"$installer\" | bash"
                .to_owned()
        }
        (Method::Installer, Agent::OpenCode) => {
            // i18n: data
            "installer=$(curl -fsSL https://opencode.ai/install)\nprintf '%s\\n' \"$installer\" | bash"
                .to_owned()
        }
        (Method::Mise, _) => {
            let package = package(agent)?;
            // mise's npm backend runs npm, which mise provides when the
            // host has none.
            format!(
                // i18n: data
                "command -v npm >/dev/null 2>&1 || mise use -g node@lts\nmise use -g npm:{package}"
            )
        }
        (Method::Npm, _) => format!("npm install -g {}", package(agent)?), // i18n: data
        _ => return None,
    };
    Some(format!(
        // i18n: data
        "if command -v {program} >/dev/null 2>&1; then exit 0; fi\n{body}\n"
    ))
}

/// A shell test that succeeds when the host holds a sign-in for `agent`:
/// its credential file, an API key in the login environment, or for
/// Claude Code on a Mac, its Keychain item.
pub(crate) fn signed_in_test(agent: Agent) -> &'static str {
    match agent {
        // i18n: data
        Agent::Claude => {
            r#"[ -n "${ANTHROPIC_API_KEY:-}" ] || [ -s "$HOME/.claude/.credentials.json" ] || { [ "$(uname -s)" = Darwin ] && security find-generic-password -s 'Claude Code-credentials' >/dev/null 2>&1; }"#
        }
        // i18n: data
        Agent::Codex => {
            r#"[ -n "${OPENAI_API_KEY:-}" ] || [ -s "${CODEX_HOME:-$HOME/.codex}/auth.json" ]"#
        }
        // i18n: data
        Agent::Gemini => {
            r#"[ -n "${GEMINI_API_KEY:-}" ] || [ -s "$HOME/.gemini/oauth_creds.json" ]"#
        }
        // i18n: data
        Agent::OpenCode => r#"[ -s "${XDG_DATA_HOME:-$HOME/.local/share}/opencode/auth.json" ]"#,
    }
}

/// The command a person runs on the host to sign in. Each works without a
/// browser on the host: it prints a link or code to open on this computer.
pub(crate) fn sign_in_command(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",                                  // i18n: data
        Agent::Codex => "codex login --device-auth || codex login", // i18n: data
        Agent::Gemini => "gemini",                                  // i18n: data
        Agent::OpenCode => "opencode auth login",                   // i18n: data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Tools = Tools {
        mise: true,
        npm: true,
        curl: true,
        git: true,
    };

    #[test]
    fn claude_always_uses_its_own_installer() {
        assert_eq!(method(Agent::Claude, ALL), Ok(Method::Installer));
        assert_eq!(method(Agent::Claude, Tools::default()), Err(Need::Curl));
    }

    #[test]
    fn mise_wins_when_the_host_has_it() {
        assert_eq!(method(Agent::Codex, ALL), Ok(Method::Mise));
        assert_eq!(method(Agent::OpenCode, ALL), Ok(Method::Mise));
    }

    #[test]
    fn without_mise_an_agent_uses_its_installer_then_npm() {
        let tools = Tools { mise: false, ..ALL };
        assert_eq!(method(Agent::OpenCode, tools), Ok(Method::Installer));
        assert_eq!(method(Agent::Gemini, tools), Ok(Method::Npm));
        let bare = Tools {
            curl: true,
            ..Tools::default()
        };
        assert_eq!(method(Agent::Codex, bare), Err(Need::NodeOrMise));
    }

    #[test]
    fn install_scripts_skip_an_installed_agent() {
        for agent in Agent::ALL {
            let tools = Tools { mise: false, ..ALL };
            let method = method(*agent, tools).unwrap_or(Method::Npm);
            let script = install_script(*agent, method).unwrap_or_default();
            assert!(
                script.starts_with(&format!("if command -v {} ", program(*agent))),
                "{script}"
            );
        }
        let mise = install_script(Agent::Codex, Method::Mise).unwrap_or_default();
        assert!(mise.contains("mise use -g npm:@openai/codex"), "{mise}");
        assert_eq!(install_script(Agent::Claude, Method::Npm), None);
    }
}
