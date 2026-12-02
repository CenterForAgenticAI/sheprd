//! Read-only detection of installed Sheprd steering hooks.
//!
//! Normal startup never creates or modifies agent configuration files. When a
//! steering hook is already configured for an ACP agent, the session enables
//! steering from the start instead of waiting for the first hook call to
//! reveal it dynamically.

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
/// Maximum directory levels walked upward looking for workspace hooks.
const MAX_ANCESTORS: usize = 32;
/// Maximum files inspected inside `.github/hooks/`.
const MAX_HOOK_FILES: usize = 32;

/// Antigravity plugin directory name installed by `sheprd-acp steer-install antigravity`.
pub(super) const ANTIGRAVITY_PLUGIN: &str = "sheprd-steer";
/// Copilot hook filename installed by `sheprd-acp steer-install copilot`.
pub(super) const COPILOT_HOOK_FILE: &str = "sheprd-steer.json";

/// Whether a Sheprd steering hook is configured for `agent` in `cwd` or the
/// user's home configuration.
pub(crate) fn installed(agent: Agent, cwd: &Path) -> bool {
    let home = std::env::home_dir();
    installed_in(agent, cwd, home.as_deref(), |key| std::env::var_os(key))
}

/// Testable core of [`installed`].
pub(crate) fn installed_in(
    agent: Agent,
    cwd: &Path,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> bool {
    match agent {
        Agent::Antigravity => antigravity_installed(cwd, home),
        Agent::Gemini => gemini_installed(cwd, home),
        Agent::Copilot => copilot_installed(cwd, home, env),
        Agent::Claude => claude_installed(home, env),
        Agent::Codex | Agent::Kimi | Agent::Muse | Agent::Opencode | Agent::Pi => false,
    }
}

fn antigravity_installed(cwd: &Path, home: Option<&Path>) -> bool {
    if let Some(home) = home {
        let config_dir = home.join(".gemini").join("config");
        let plugin_hooks = config_dir
            .join("plugins")
            .join(ANTIGRAVITY_PLUGIN)
            .join("hooks.json");
        if plugin_hooks.is_file()
            && !antigravity_plugin_disabled(&config_dir.join("config.json"))
            && file_mentions_steer_pop(&plugin_hooks)
        {
            return true;
        }
        if file_mentions_steer_pop(&config_dir.join("hooks.json")) {
            return true;
        }
    }
    workspace_ancestors(cwd).any(|dir| {
        [".agents", ".agent", "_agents", "_agent"]
            .iter()
            .any(|root| file_mentions_steer_pop(&dir.join(root).join("hooks.json")))
    })
}

/// Whether Antigravity's `config.json` explicitly disables `sheprd-steer`.
fn antigravity_plugin_disabled(config_path: &Path) -> bool {
    let Some(text) = read_bounded(config_path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    value
        .pointer(&format!("/plugins/{ANTIGRAVITY_PLUGIN}/enabled"))
        .and_then(Value::as_bool)
        == Some(false)
}

fn gemini_installed(cwd: &Path, home: Option<&Path>) -> bool {
    if let Some(home) = home
        && file_mentions_steer_pop(&home.join(".gemini").join("settings.json"))
    {
        return true;
    }
    workspace_ancestors(cwd)
        .any(|dir| file_mentions_steer_pop(&dir.join(".gemini").join("settings.json")))
}

fn copilot_installed(
    cwd: &Path,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> bool {
    let copilot_home = env("COPILOT_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".copilot")));
    if let Some(dir) = copilot_home {
        let hooks_dir = dir.join("hooks");
        if file_mentions_steer_pop(&hooks_dir.join(COPILOT_HOOK_FILE))
            || dir_mentions_steer_pop(&hooks_dir)
        {
            return true;
        }
    }
    workspace_ancestors(cwd).any(|dir| dir_mentions_steer_pop(&dir.join(".github").join("hooks")))
}

fn claude_installed(home: Option<&Path>, env: impl Fn(&str) -> Option<OsString>) -> bool {
    let claude_dir = env("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".claude")));
    claude_dir
        .as_deref()
        .is_some_and(|dir| file_mentions_steer_pop(&dir.join("settings.json")))
}

/// Walks from `cwd` upward, stopping after the first directory containing `.git`
/// or after [`MAX_ANCESTORS`] steps.
fn workspace_ancestors(cwd: &Path) -> impl Iterator<Item = &Path> {
    let mut current = Some(cwd);
    let mut steps = 0usize;
    std::iter::from_fn(move || {
        let dir = current?;
        if steps >= MAX_ANCESTORS {
            current = None;
            return None;
        }
        steps += 1;
        current = if dir.join(".git").exists() {
            None
        } else {
            dir.parent()
        };
        Some(dir)
    })
}

fn dir_mentions_steer_pop(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().take(MAX_HOOK_FILES).any(|entry| {
        let path = entry.path();
        path.extension().is_some_and(|ext| ext == "json") && file_mentions_steer_pop(&path)
    })
}

fn file_mentions_steer_pop(path: &Path) -> bool {
    read_bounded(path).is_some_and(|text| text.contains(POP_COMMAND))
}

fn read_bounded(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_CONFIG_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}
