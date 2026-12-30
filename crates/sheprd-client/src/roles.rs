//! The roles a person can have an agent act in, such as a reviewer or a
//! security auditor: Sheprd's own, and those kept as Markdown files in
//! `~/.config/sheprd/roles/` (under `XDG_CONFIG_HOME` when set,
//! `%APPDATA%\sheprd\roles\` on Windows).
//!
//! A file starts with its settings between two `---` lines, then holds the
//! role's instructions. One named after a built-in role replaces it, so
//! removing the file brings the built-in back, and a built-in nobody edited
//! follows the version Sheprd ships.
//!
//! All disk operations here are blocking: run them off the UI thread.

use std::{
    fs, io,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
};

use sheprd_chat_protocol::{MAX_ROLE_INSTRUCTIONS, Role, RoleBrief, RoleColor, RoleIcon};

use crate::{config_migration, local_path};

/// Subdirectory of Sheprd's configuration directory holding the role files.
pub const DIR_NAME: &str = "roles";

/// The most roles listed, the built-in ones included.
pub const MAX_ROLES: usize = 64;

/// The most bytes read of one file: its instructions and their settings.
const MAX_FILE: u64 = MAX_ROLE_INSTRUCTIONS as u64 + 4096;

/// Sheprd's own roles by id, in the order shown.
const BUILTINS: &[(&str, &str)] = &[
    ("builder", include_str!("../prompts/roles/builder.md")),
    ("reviewer", include_str!("../prompts/roles/reviewer.md")),
    (
        "security-auditor",
        include_str!("../prompts/roles/security-auditor.md"),
    ),
    ("planner", include_str!("../prompts/roles/planner.md")),
    ("debugger", include_str!("../prompts/roles/debugger.md")),
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("a role needs a short plain name and instructions of at most 32 KiB")]
    Invalid,
    #[error("there are already {MAX_ROLES} roles")]
    Full,
    #[error("could not write the role's file: {0}")]
    Io(#[from] io::Error),
}

/// A role, and where it comes from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Kept {
    pub brief: RoleBrief,
    /// Sheprd ships a role with this id.
    pub builtin: bool,
    /// A file of the person's own holds it.
    pub edited: bool,
}

/// Every role, and the files that could not be read as one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Roles {
    pub roles: Vec<Kept>,
    /// Their file names, for Settings to name.
    pub broken: Vec<String>,
}

impl Roles {
    pub fn get(&self, id: &str) -> Option<&Kept> {
        self.roles.iter().find(|kept| kept.brief.role.id == id)
    }

    /// The role called `wanted`: its id, or its name in any case.
    pub fn find(&self, wanted: &str) -> Option<&Kept> {
        let wanted = wanted.trim();
        self.get(wanted).or_else(|| {
            let wanted = wanted.to_lowercase();
            self.roles
                .iter()
                .find(|kept| kept.brief.role.name.to_lowercase() == wanted)
        })
    }

    /// An id for a new role called `name`, which none has yet.
    fn new_id(&self, name: &str) -> String {
        let mut id = String::new();
        for c in name.chars().flat_map(char::to_lowercase) {
            if c.is_ascii_alphanumeric() {
                id.push(c);
            } else if !id.is_empty() && !id.ends_with('-') {
                id.push('-');
            }
        }
        // Leaves room for the number of a second role of the same name.
        id.truncate(sheprd_chat_protocol::MAX_ROLE_ID - 4);
        let id = match id.trim_end_matches('-') {
            "" => "role",
            id => id,
        };
        let taken = |id: &str| {
            // "sheprd chat role none" ends the current role.
            id == "none"
                || self.get(id).is_some()
                || self.broken.iter().any(|name| stem(name) == Some(id))
        };
        if !taken(id) {
            return id.to_owned();
        }
        (2..)
            .map(|number| format!("{id}-{number}"))
            .find(|id| !taken(id))
            .unwrap_or_default()
    }
}

/// The person's roles directory (`~/.config/sheprd/roles` by default).
pub fn dir() -> Result<PathBuf, local_path::PathError> {
    Ok(local_path::config_dir()?.join(DIR_NAME))
}

/// Sheprd's own roles, as shipped.
pub fn builtins() -> Vec<Kept> {
    BUILTINS
        .iter()
        .filter_map(|(id, text)| {
            Some(Kept {
                brief: parse(id, text)?,
                builtin: true,
                edited: false,
            })
        })
        .collect()
}

/// Every role: Sheprd's own first, each as `dir` has it when it does, then
/// the person's by name.
pub fn list(dir: &Path) -> Roles {
    let mut roles = builtins();
    let builtin = roles.len();
    let mut broken = Vec::new();
    // Bounded like the roles themselves: nothing sensible fills it.
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    for entry in entries.take(MAX_ROLES * 4) {
        let Ok(file) = entry.file_name().into_string() else {
            continue;
        };
        if file.starts_with('.') || !file.ends_with(".md") {
            continue;
        }
        let read = stem(&file).and_then(|id| parse(id, &read(&entry.path()).ok()?));
        let Some(brief) = read else {
            broken.push(file);
            continue;
        };
        match roles[..builtin]
            .iter_mut()
            .find(|kept| kept.brief.role.id == brief.role.id)
        {
            Some(kept) => {
                kept.brief = brief;
                kept.edited = true;
            }
            None => roles.push(Kept {
                brief,
                builtin: false,
                edited: true,
            }),
        }
    }
    roles[builtin..].sort_by_cached_key(|kept| {
        let role = &kept.brief.role;
        (role.name.to_lowercase(), role.id.clone())
    });
    roles.truncate(MAX_ROLES);
    broken.sort();
    Roles { roles, broken }
}

/// Assign a fresh id on disk. Even another process creating a role after
/// the directory was read cannot have its file replaced by this save.
pub fn create(dir: &Path, brief: &RoleBrief) -> Result<(), Error> {
    let mut file = prepare(dir, brief)?;
    let mut known = list(dir);
    if known.roles.len() >= MAX_ROLES {
        return Err(Error::Full);
    }
    for _ in 0..MAX_ROLES {
        let id = known.new_id(&brief.role.name);
        match file.persist_noclobber(path(dir, &id)) {
            Ok(_) => return Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                file = error.file;
                known.broken.push(format!("{id}.md"));
            }
            Err(error) => return Err(error.error.into()),
        }
    }
    Err(Error::Full)
}

fn prepare(dir: &Path, brief: &RoleBrief) -> Result<tempfile::NamedTempFile, Error> {
    if !brief.is_valid() {
        return Err(Error::Invalid);
    }
    config_migration::create_config_dir(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(write(brief).as_bytes())?;
    file.as_file().sync_data()?;
    Ok(file)
}

/// Writes `brief` to its file in `dir`, whole or not at all.
pub fn save(dir: &Path, brief: &RoleBrief) -> Result<(), Error> {
    let file = prepare(dir, brief)?;
    let known = list(dir);
    if known.get(&brief.role.id).is_none() && known.roles.len() >= MAX_ROLES {
        return Err(Error::Full);
    }
    file.persist(path(dir, &brief.role.id))
        .map_err(|error| error.error)?;
    Ok(())
}

/// Removes the file of role `id`: a built-in one is as shipped again, and
/// one of the person's own is gone.
pub fn remove(dir: &Path, id: &str) -> Result<(), Error> {
    if !sheprd_chat_protocol::is_role_id(id) {
        return Err(Error::Invalid);
    }
    match fs::remove_file(path(dir, id)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.md"))
}

fn stem(file: &str) -> Option<&str> {
    file.strip_suffix(".md")
}

/// Reads a regular file of bounded size: a pipe or a device left there would
/// hold up the list.
fn read(path: &Path) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = String::new();
    let read = fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_string(&mut text)?;
    if read as u64 > MAX_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(text)
}

/// The role `id` a file's `text` describes, unless it is no valid one.
fn parse(id: &str, text: &str) -> Option<RoleBrief> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n");
    let (settings, instructions) = text.strip_prefix("---\n")?.split_once("\n---\n")?;
    let mut brief = RoleBrief {
        role: Role {
            id: id.to_owned(),
            ..Role::default()
        },
        instructions: instructions.trim().to_owned(),
        ..RoleBrief::default()
    };
    for line in settings.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            // keep-sorted start block=yes
            "color" => brief.role.color = RoleColor::from(value),
            "icon" => brief.role.icon = RoleIcon::from(value),
            "model" => brief.model = (!value.is_empty()).then(|| value.to_owned()),
            "modes" => brief.modes = split_modes(value),
            "name" => brief.role.name = value.to_owned(),
            // keep-sorted end
            // A newer Sheprd's, or the person's own.
            _ => {}
        }
    }
    brief.is_valid().then_some(brief)
}

/// The permission modes `text` lists, separated by commas.
pub fn split_modes(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|mode| !mode.is_empty())
        .map(str::to_owned)
        .collect()
}

fn write(brief: &RoleBrief) -> String {
    let Role {
        name, icon, color, ..
    } = &brief.role;
    let mut text = format!(
        "---\nname: {}\nicon: {}\ncolor: {}\n",
        name.trim(),
        icon.name(),
        color.name()
    );
    // On one line each, whatever was typed.
    let one_line = |text: &str| text.replace(['\r', '\n'], " ");
    if let Some(model) = &brief.model {
        text.push_str(&format!("model: {}\n", one_line(model)));
    }
    if !brief.modes.is_empty() {
        text.push_str(&format!("modes: {}\n", one_line(&brief.modes.join(", "))));
    }
    text.push_str("---\n");
    text.push_str(brief.instructions.trim());
    text.push('\n');
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
