//! Explicit, host-local opt-in installation of Sheprd steering hooks.
//!
//! Normal discovery and chat startup never call this module. Users run
//! `sheprd-acp steer-install <agent>` (or `--uninstall`) explicitly on each
//! host where hook-based mid-turn steering is wanted.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use sheprd_client::settings_files;

use super::{
    Format, POP_COMMAND,
    detect::{ANTIGRAVITY_PLUGIN, COPILOT_HOOK_FILE},
    error::{Error, Result},
};

/// Agents whose hook configuration `sheprd-acp steer-install` can manage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Antigravity,
    Claude,
    Copilot,
    Gemini,
}

impl Target {
    pub(crate) const NAMES: &'static str = "antigravity|claude|copilot|gemini";

    pub(crate) fn format(self) -> Format {
        match self {
            Self::Antigravity => Format::Antigravity,
            Self::Claude => Format::Claude,
            Self::Copilot => Format::Copilot,
            Self::Gemini => Format::Gemini,
        }
    }
}

impl std::str::FromStr for Target {
    type Err = ();

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        match text {
            "antigravity" => Ok(Self::Antigravity),
            "claude" => Ok(Self::Claude),
            "copilot" => Ok(Self::Copilot),
            "gemini" => Ok(Self::Gemini),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstallOptions {
    pub target: Target,
    pub uninstall: bool,
}

pub(crate) fn run(options: InstallOptions) -> Result<()> {
    let home = std::env::home_dir().ok_or(Error::NoHome)?;
    if options.uninstall {
        return uninstall(options.target, &home, |key| std::env::var_os(key));
    }
    let program = match std::env::var_os("SHEPRD_ACP_BINARY") {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe().map_err(Error::NoBinary)?,
    };
    install(options.target, &home, |key| std::env::var_os(key), &program)
}

/// Installs the steering hook for `target`, pinning `program` as its binary.
pub(crate) fn install(
    target: Target,
    home: &Path,
    env: impl Fn(&str) -> Option<OsString>,
    program: &Path,
) -> Result<()> {
    let binary = path_text(program)?;
    let command = hook_command(binary, target.format());
    let mut writes: Vec<(PathBuf, String)> = Vec::new();
    match target {
        Target::Antigravity => {
            let plugin_dir = antigravity_plugin_dir(home);
            path_text(&plugin_dir)?;
            let plugin_json = plugin_dir.join("plugin.json");
            let hooks_json = plugin_dir.join("hooks.json");
            let manifest = json!({
                "name": ANTIGRAVITY_PLUGIN,
                "version": env!("CARGO_PKG_VERSION"),
            });
            let handler = json!({
                "type": "command",
                "command": command,
                "timeout": 5,
            });
            let hooks = json!({
                ANTIGRAVITY_PLUGIN: {
                    "PreInvocation": [handler.clone()],
                    "PostInvocation": [handler],
                }
            });
            writes.push((plugin_json.clone(), encode(&manifest, &plugin_json)?));
            writes.push((hooks_json.clone(), encode(&hooks, &hooks_json)?));
        }
        Target::Gemini => {
            let config = home.join(".gemini").join("settings.json");
            path_text(&config)?;
            let mut value = read_json(&config)?;
            let entry = json!({
                "matcher": "*",
                "hooks": [{
                    "type": "command",
                    "command": command,
                    "timeout": 5000,
                }],
            });
            upsert_hook_group(&mut value, "AfterTool", entry, target.format(), &config)?;
            writes.push((config.clone(), encode(&value, &config)?));
        }
        Target::Claude => {
            let dir = claude_dir(home, env);
            let config = dir.join("settings.json");
            path_text(&config)?;
            let mut value = read_json(&config)?;
            let entry = json!({
                "matcher": "*",
                "hooks": [{
                    "type": "command",
                    "command": command,
                    "timeout": 5,
                }],
            });
            upsert_hook_group(&mut value, "PostToolUse", entry, target.format(), &config)?;
            writes.push((config.clone(), encode(&value, &config)?));
        }
        Target::Copilot => {
            let dir = copilot_dir(home, env);
            let config = dir.join("hooks").join(COPILOT_HOOK_FILE);
            path_text(&config)?;
            let mut handler = serde_json::Map::new();
            handler.insert("type".to_owned(), json!("command"));
            if cfg!(windows) {
                handler.insert(
                    "powershell".to_owned(),
                    json!(powershell_command(binary, target.format())),
                );
            } else {
                handler.insert("bash".to_owned(), json!(command));
            }
            handler.insert("timeoutSec".to_owned(), json!(5));
            let value = json!({
                "version": 1,
                "hooks": {
                    "postToolUse": [Value::Object(handler)],
                },
            });
            writes.push((config.clone(), encode(&value, &config)?));
        }
    }
    for (path, text) in writes {
        settings_files::replace(&path, &text).map_err(|source| Error::Io { path, source })?;
    }
    Ok(())
}

/// Removes the Sheprd steering hook for `target`, preserving all other hooks.
pub(crate) fn uninstall(
    target: Target,
    home: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<()> {
    match target {
        Target::Antigravity => {
            let plugin_dir = antigravity_plugin_dir(home);
            remove_if_exists(&plugin_dir.join("hooks.json"))?;
            remove_if_exists(&plugin_dir.join("plugin.json"))?;
            let _ = std::fs::remove_dir(&plugin_dir);
            Ok(())
        }
        Target::Copilot => {
            let config = copilot_dir(home, env).join("hooks").join(COPILOT_HOOK_FILE);
            remove_if_exists(&config)
        }
        Target::Gemini => {
            let config = home.join(".gemini").join("settings.json");
            remove_from_settings(&config, "AfterTool", target.format())
        }
        Target::Claude => {
            let config = claude_dir(home, env).join("settings.json");
            remove_from_settings(&config, "PostToolUse", target.format())
        }
    }
}

fn antigravity_plugin_dir(home: &Path) -> PathBuf {
    home.join(".gemini")
        .join("config")
        .join("plugins")
        .join(ANTIGRAVITY_PLUGIN)
}

fn claude_dir(home: &Path, env: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    env("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"))
}

fn copilot_dir(home: &Path, env: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    env("COPILOT_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".copilot"))
}

fn hook_command(binary: &str, format: Format) -> String {
    if cfg!(windows) {
        format!("\"{binary}\" {POP_COMMAND} --format {}", format.as_str())
    } else {
        format!(
            "{} {POP_COMMAND} --format {}",
            sheprd_client::shell_quote(binary),
            format.as_str()
        )
    }
}

fn powershell_command(binary: &str, format: Format) -> String {
    format!(
        "& '{}' {POP_COMMAND} --format {}",
        binary.replace('\'', "''"),
        format.as_str()
    )
}

fn is_owned_hook(hook: &Value, format: Format) -> bool {
    let needle = format!("{POP_COMMAND} --format {}", format.as_str());
    ["command", "bash", "powershell"].iter().any(|key| {
        hook.get(key)
            .and_then(Value::as_str)
            .is_some_and(|command| command.contains(&needle))
    })
}

fn upsert_hook_group(
    value: &mut Value,
    event: &str,
    entry: Value,
    format: Format,
    path: &Path,
) -> Result<()> {
    let hooks = object(value, path)?
        .entry("hooks")
        .or_insert_with(|| json!({}));
    let list = object(hooks, path)?
        .entry(event)
        .or_insert_with(|| json!([]));
    let array = list.as_array_mut().ok_or_else(|| Error::Shape {
        path: path.to_owned(),
        expected: "a JSON array",
    })?;
    prune_owned(array, format);
    array.push(entry);
    Ok(())
}

fn remove_from_settings(config: &Path, event: &str, format: Format) -> Result<()> {
    let Some(text) = settings_files::read(config).map_err(|source| Error::Io {
        path: config.to_owned(),
        source,
    })?
    else {
        return Ok(());
    };
    let mut value: Value = serde_json::from_str(&text).map_err(|source| Error::Json {
        path: config.to_owned(),
        source,
    })?;
    let changed = value
        .as_object_mut()
        .and_then(|root| root.get_mut("hooks"))
        .and_then(Value::as_object_mut)
        .and_then(|hooks| hooks.get_mut(event))
        .and_then(Value::as_array_mut)
        .is_some_and(|array| prune_owned(array, format));
    if changed {
        let encoded = encode(&value, config)?;
        settings_files::replace(config, &encoded).map_err(|source| Error::Io {
            path: config.to_owned(),
            source,
        })?;
    }
    Ok(())
}

fn prune_owned(array: &mut Vec<Value>, format: Format) -> bool {
    let before = array.len();
    let mut changed = false;
    array.retain_mut(|group| {
        if is_owned_hook(group, format) {
            changed = true;
            return false;
        }
        if let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            let group_before = hooks.len();
            hooks.retain(|hook| !is_owned_hook(hook, format));
            if hooks.len() != group_before {
                changed = true;
                return !hooks.is_empty();
            }
        }
        true
    });
    changed || array.len() != before
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

fn path_text(path: &Path) -> Result<&str> {
    if !path.is_absolute() {
        return Err(Error::Path(path.to_owned()));
    }
    path.to_str().ok_or_else(|| Error::Path(path.to_owned()))
}

fn read_json(path: &Path) -> Result<Value> {
    match settings_files::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })? {
        Some(text) => serde_json::from_str(&text).map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        }),
        None => Ok(json!({})),
    }
}

fn object<'a>(value: &'a mut Value, path: &Path) -> Result<&'a mut serde_json::Map<String, Value>> {
    value.as_object_mut().ok_or_else(|| Error::Shape {
        path: path.to_owned(),
        expected: "a JSON object",
    })
}

fn encode(value: &Value, path: &Path) -> Result<String> {
    serde_json::to_string_pretty(value)
        .map(|text| text + "\n")
        .map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        })
}
