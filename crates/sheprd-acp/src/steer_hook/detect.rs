//! Read-only detection of user-installed Sheprd steering hooks.
//!
//! Normal startup never creates or modifies agent configuration files, and
//! static detection only inspects the user's own home/config directory (never
//! untrusted workspace files in the opened repository). Workspace hooks that
//! the harness actually executes still enable hook steering dynamically on
//! their first authenticated `steer-pop` probe.

use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;
use sheprd_chat_protocol::Agent;

use super::POP_COMMAND;

/// Bounded read limit for hook/settings inspection.
const MAX_CONFIG_BYTES: u64 = 256 * 1024;
/// Maximum files inspected inside `$COPILOT_HOME/hooks/`.
const MAX_HOOK_FILES: usize = 32;

/// Antigravity plugin directory name installed by `sheprd-acp steer-install antigravity`.
pub(super) const ANTIGRAVITY_PLUGIN: &str = "sheprd-steer";
/// Copilot hook filename installed by `sheprd-acp steer-install copilot`.
pub(super) const COPILOT_HOOK_FILE: &str = "sheprd-steer.json";

/// Whether a Sheprd steering hook is configured for `agent` in the user's own
/// home/config directory.
pub(crate) fn installed(agent: Agent) -> bool {
    let home = std::env::home_dir();
    installed_in(agent, home.as_deref(), |key| std::env::var_os(key))
}

/// Testable core of [`installed`].
pub(crate) fn installed_in(
    agent: Agent,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> bool {
    match agent {
        Agent::Antigravity => antigravity_installed(home),
        Agent::Gemini => gemini_installed(home),
        Agent::Copilot => copilot_installed(home, env),
        Agent::Claude => claude_installed(home, env),
        Agent::Codex
        | Agent::Kimi
        | Agent::Moltis
        | Agent::Muse
        | Agent::Omp
        | Agent::Opencode
        | Agent::Pi => false,
    }
}

fn antigravity_installed(home: Option<&Path>) -> bool {
    let Some(home) = home else {
        return false;
    };
    let config_dir = home.join(".gemini").join("config");
    let plugin_hooks = config_dir
        .join("plugins")
        .join(ANTIGRAVITY_PLUGIN)
        .join("hooks.json");
    if !antigravity_plugin_disabled(&config_dir.join("config.json"))
        && antigravity_hooks_register_steer_pop(&plugin_hooks)
    {
        return true;
    }
    antigravity_hooks_register_steer_pop(&config_dir.join("hooks.json"))
}

/// Whether Antigravity's `config.json` explicitly disables `sheprd-steer`.
fn antigravity_plugin_disabled(config_path: &Path) -> bool {
    read_json(config_path).is_some_and(|value| {
        value
            .pointer(&format!("/plugins/{ANTIGRAVITY_PLUGIN}/enabled"))
            .and_then(Value::as_bool)
            == Some(false)
    })
}

/// Verifies an Antigravity `hooks.json` registers an enabled `PreInvocation`
/// or `PostInvocation` command handler invoking `steer-pop`.
fn antigravity_hooks_register_steer_pop(path: &Path) -> bool {
    let Some(Value::Object(root)) = read_json(path) else {
        return false;
    };
    root.values().any(|spec| {
        let Some(spec) = spec.as_object() else {
            return false;
        };
        if spec.get("enabled").and_then(Value::as_bool) == Some(false) {
            return false;
        }
        ["PreInvocation", "PostInvocation"].iter().any(|event| {
            spec.get(*event)
                .and_then(Value::as_array)
                .is_some_and(|handlers| handlers.iter().any(handler_runs_steer_pop))
        })
    })
}

fn gemini_installed(home: Option<&Path>) -> bool {
    home.is_some_and(|home| {
        settings_event_registers_steer_pop(&home.join(".gemini").join("settings.json"), "AfterTool")
    })
}

fn copilot_installed(home: Option<&Path>, env: impl Fn(&str) -> Option<OsString>) -> bool {
    let copilot_home = env("COPILOT_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".copilot")));
    let Some(dir) = copilot_home else {
        return false;
    };
    let hooks_dir = dir.join("hooks");
    if copilot_file_registers_steer_pop(&hooks_dir.join(COPILOT_HOOK_FILE)) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(&hooks_dir) else {
        return false;
    };
    entries.flatten().take(MAX_HOOK_FILES).any(|entry| {
        let path = entry.path();
        path.extension().is_some_and(|ext| ext == "json") && copilot_file_registers_steer_pop(&path)
    })
}

fn copilot_file_registers_steer_pop(path: &Path) -> bool {
    let Some(value) = read_json(path) else {
        return false;
    };
    value
        .pointer("/hooks/postToolUse")
        .and_then(Value::as_array)
        .is_some_and(|handlers| handlers.iter().any(handler_runs_steer_pop))
}

fn claude_installed(home: Option<&Path>, env: impl Fn(&str) -> Option<OsString>) -> bool {
    let claude_dir = env("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".claude")));
    claude_dir.as_deref().is_some_and(|dir| {
        settings_event_registers_steer_pop(&dir.join("settings.json"), "PostToolUse")
    })
}

/// Verifies a Gemini or Claude `settings.json` registers a command hook under
/// `hooks.<event>` invoking `steer-pop`.
fn settings_event_registers_steer_pop(path: &Path, event: &str) -> bool {
    let Some(value) = read_json(path) else {
        return false;
    };
    value
        .get("hooks")
        .and_then(|hooks| hooks.get(event))
        .and_then(Value::as_array)
        .is_some_and(|groups| {
            groups.iter().any(|group| {
                handler_runs_steer_pop(group)
                    || group
                        .get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|handlers| handlers.iter().any(handler_runs_steer_pop))
            })
        })
}

fn handler_runs_steer_pop(handler: &Value) -> bool {
    let is_command = handler
        .get("type")
        .and_then(Value::as_str)
        .is_none_or(|kind| kind == "command");
    if !is_command {
        return false;
    }
    ["command", "bash", "powershell"].iter().any(|key| {
        handler
            .get(*key)
            .and_then(Value::as_str)
            .is_some_and(command_invokes_steer_pop)
    })
}

fn command_invokes_steer_pop(command: &str) -> bool {
    command.split_whitespace().any(|token| token == POP_COMMAND)
}

fn read_json(path: &Path) -> Option<Value> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_CONFIG_BYTES {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}
