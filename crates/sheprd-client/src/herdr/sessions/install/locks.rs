//! Explicit, host-local opt-in installation of Sheprd automatic file-lock hooks
//! for Claude Code, Codex, and OpenCode. Never replaces user hooks.

use super::{append, encode, object, path_text, read, read_json};
use crate::{
    herdr::AgentKind,
    herdr::sessions::install::{Error, Result},
    settings_files,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

const CLAUDE_MATCHER: &str = "Edit|Write|MultiEdit|NotebookEdit|Bash";

/// Installs opt-in file-lock hooks (`PreToolUse` + `Stop` / `SessionEnd` or
/// OpenCode `tool.execute.before` / `session.idle`) without replacing user hooks.
pub fn run_locks(
    agent: AgentKind,
    home: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos", windows)) {
        return Err(Error::UnsupportedPlatform);
    }
    let directory = match agent {
        AgentKind::Claude => env("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".claude")),
        AgentKind::Codex => env("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex")),
        AgentKind::Opencode => env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("opencode"),
        _ => return Err(Error::UnsupportedAgent),
    };
    path_text(&directory)?;
    let program = env("SHEPRD_BINARY").map(PathBuf::from);
    if let Some(program) = &program {
        path_text(program)?;
    }

    let mut writes = Vec::new();
    match agent {
        AgentKind::Claude | AgentKind::Codex => {
            let owned = directory.join("sheprd-file-locks");
            let codex = agent == AgentKind::Codex;
            let (pre_script, pre_source, pre_command) = build_hook_script(
                &owned,
                "sheprd-lock-pre-tool-use",
                include_str!("../assets/sheprd-lock-pre-tool-use.sh"),
                include_str!("../assets/sheprd-lock-pre-tool-use.ps1"),
                program.as_deref(),
            )?;
            let (rel_script, rel_source, rel_command) = build_hook_script(
                &owned,
                "sheprd-lock-release-turn",
                include_str!("../assets/sheprd-lock-release-turn.sh"),
                include_str!("../assets/sheprd-lock-release-turn.ps1"),
                program.as_deref(),
            )?;

            let config = directory.join(if codex { "hooks.json" } else { "settings.json" });
            let mut value = read_json(&config)?;
            let hooks = object(&mut value, &config)?
                .entry("hooks")
                .or_insert_with(|| json!({}));
            let hooks_obj = object(hooks, &config)?;

            let pre_entry = if codex {
                json!({
                    "hooks": [{"type": "command", "command": pre_command, "timeout": 610}]
                })
            } else {
                json!({
                    "matcher": CLAUDE_MATCHER,
                    "hooks": [{"type": "command", "command": pre_command, "timeout": 610}]
                })
            };
            let pre_list = hooks_obj.entry("PreToolUse").or_insert_with(|| json!([]));
            replace_lock_hook(pre_list, pre_entry, &pre_script, &config)?;

            let stop_entry = json!({
                "hooks": [{"type": "command", "command": rel_command, "timeout": 10}]
            });
            let stop_list = hooks_obj.entry("Stop").or_insert_with(|| json!([]));
            replace_lock_hook(stop_list, stop_entry.clone(), &rel_script, &config)?;

            if !codex {
                let end_list = hooks_obj.entry("SessionEnd").or_insert_with(|| json!([]));
                replace_lock_hook(end_list, stop_entry, &rel_script, &config)?;
            }

            writes.push((pre_script, pre_source));
            writes.push((rel_script, rel_source));
            writes.push((config.clone(), encode(&value, &config)?));

            if codex {
                let toml_path = directory.join("config.toml");
                let mut document = read(&toml_path)?
                    .unwrap_or_default()
                    .parse::<toml_edit::DocumentMut>()
                    .map_err(|source| Error::Toml {
                        path: toml_path.clone(),
                        source,
                    })?;
                if !document.contains_key("features") {
                    document["features"] = toml_edit::Item::Table(toml_edit::Table::new());
                }
                let features =
                    document["features"]
                        .as_table_like_mut()
                        .ok_or_else(|| Error::Shape {
                            path: toml_path.clone(),
                            expected: "a features table",
                        })?;
                features.insert("hooks", toml_edit::value(true));
                writes.push((toml_path, document.to_string()));
            }
        }
        AgentKind::Opencode => {
            let owned = directory.join("sheprd-file-locks");
            let config = directory.join("opencode.json");
            let mut value = read_json(&config)?;
            let plugins = object(&mut value, &config)?
                .entry("plugin")
                .or_insert_with(|| json!([]));
            let plugin_entry = format!("file://{}", path_text(&owned.join("locks.mjs"))?);
            append(plugins, json!(plugin_entry), &config)?;

            let mut source = include_str!("../assets/opencode/locks.mjs").to_owned();
            if let Some(program) = &program {
                source = source.replacen(
                    "\"sheprd\"",
                    encode(&json!(path_text(program)?), &owned)?.trim(),
                    1,
                );
            }
            writes.push((owned.join("locks.mjs"), source));
            writes.push((config.clone(), encode(&value, &config)?));
        }
        _ => return Err(Error::UnsupportedAgent),
    }

    for (path, text) in writes {
        settings_files::replace(&path, &text).map_err(|source| Error::Io { path, source })?;
    }
    Ok(())
}

fn build_hook_script(
    owned: &Path,
    stem: &str,
    posix_src: &str,
    ps1_src: &str,
    program: Option<&Path>,
) -> Result<(PathBuf, String, String)> {
    if cfg!(windows) {
        let script = owned.join(format!("{stem}.ps1"));
        let mut source = ps1_src.to_owned();
        if let Some(program) = program {
            source = source.replace(
                "'sheprd'",
                &format!("'{}'", path_text(program)?.replace('\'', "''")),
            );
        }
        let command = format!(
            "powershell.exe -NoProfile -NonInteractive -File \"{}\"",
            path_text(&script)?
        );
        Ok((script, source, command))
    } else {
        let script = owned.join(format!("{stem}.sh"));
        let command = match program {
            Some(program) => format!(
                "env SHEPRD_BINARY={} sh {}",
                crate::shell_quote(path_text(program)?),
                crate::shell_quote(path_text(&script)?)
            ),
            None => format!("sh {}", crate::shell_quote(path_text(&script)?)),
        };
        Ok((script, posix_src.to_owned(), command))
    }
}

fn replace_lock_hook(value: &mut Value, entry: Value, script: &Path, path: &Path) -> Result<()> {
    let array = value.as_array_mut().ok_or_else(|| Error::Shape {
        path: path.to_owned(),
        expected: "a JSON array",
    })?;
    let script = path_text(script)?;
    let posix = format!("sh {}", crate::shell_quote(script));
    let windows = format!("powershell.exe -NoProfile -NonInteractive -File \"{script}\"");
    let owned = |hook: &Value| {
        hook.get("command")
            .and_then(Value::as_str)
            .is_some_and(|command| {
                command == posix
                    || command == windows
                    || (command.starts_with("env SHEPRD_BINARY=") && command.ends_with(&posix))
            })
    };
    array.retain_mut(|group| {
        if owned(group) {
            return false;
        }
        if let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            let had_owned = hooks.iter().any(&owned);
            hooks.retain(|hook| !owned(hook));
            return !had_owned || !hooks.is_empty();
        }
        true
    });
    array.push(entry);
    Ok(())
}

#[cfg(test)]
mod tests;
