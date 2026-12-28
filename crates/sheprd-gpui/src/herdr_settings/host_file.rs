//! A settings file on another host, read and replaced over one-shot scripts.
//! Blocking: call only from a background worker.

use super::Error;
use sheprd_client::{ScriptHost, ScriptLimits, run_script, shell_quote};
use std::{sync::atomic::AtomicBool, time::Duration};

/// A remote edit embeds no file in a command line, but the whole file still
/// crosses SSH twice per save. Real configs are a few KiB.
const LIMIT: u64 = 64 * 1024;
const PRESENT: &str = "herdr-config:present\n";
const UNSAFE_EXIT: i32 = 65;
const OUTDATED_EXIT: i32 = 66;
const CONFLICT_EXIT: i32 = 75;
const LIMITS: ScriptLimits = ScriptLimits {
    output: LIMIT + PRESENT.len() as u64,
    idle: Duration::from_secs(20),
};

/// The two files Settings edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostFile {
    /// Herdr's `config.toml`.
    Herdr,
    /// Sheprd's own overrides, `config-gpui.local.toml`.
    Sheprd,
}

impl HostFile {
    /// Shell lines that set `path`.
    fn find(self) -> String {
        match self {
            // The path Herdr's release build reads, as the SSH login
            // environment resolves it, matching the local
            // `daemon_config_path`. A daemon started with a different
            // `HERDR_CONFIG_PATH` than SSH sessions get is not reachable.
            Self::Herdr => {
                r#"path=${HERDR_CONFIG_PATH:-${XDG_CONFIG_HOME:-$HOME/.config}/herdr/config.toml}"#
                    .to_owned()
            }
            // Like the app there, writes to the file a link points at, and
            // never to a link's missing target. Settings an older Sheprd
            // left elsewhere are its own to move: overrides written beside
            // them would hide them or read as a conflict.
            Self::Sheprd => format!(
                // i18n: data
                r#"root=${{XDG_CONFIG_HOME:-$HOME/.config}}
path=$root/sheprd/config-gpui.local.toml
if [ ! -e "$path" ] && [ ! -L "$path" ]; then
  if [ -e "$root/herdr/config-gpui.local.toml" ]; then exit {OUTDATED_EXIT}; fi
  for old in "$root/sheprd/config-gpui.toml" "$root/herdr/config-gpui.toml"; do
    [ -e "$old" ] || continue
    [ "$(head -n 1 "$old" | tr -d '\r')" = {managed} ] || exit {OUTDATED_EXIT}
  done
fi
links=0
while [ -L "$path" ]; do
  links=$((links + 1))
  [ "$links" -le 16 ] || exit {UNSAFE_EXIT}
  next=$(readlink "$path") || exit {UNSAFE_EXIT}
  case $next in /*) path=$next ;; *) path=$(dirname -- "$path")/$next ;; esac
done
if [ "$links" -gt 0 ] && [ ! -f "$path" ]; then exit {UNSAFE_EXIT}; fi"#,
                managed = shell_quote(sheprd_client::settings_files::MANAGED_HEADER),
            ),
        }
    }

    /// The file's text, or `None` when the host has none.
    pub(crate) fn read(
        self,
        host: ScriptHost<'_>,
        cancelled: &AtomicBool,
    ) -> Result<Option<String>, Error> {
        self.read_with(host, "", cancelled)
    }

    /// Replaces the file with `text`, failing with `RemoteConflict` unless it
    /// still holds exactly `expected`.
    pub(crate) fn write(
        self,
        host: ScriptHost<'_>,
        expected: Option<&str>,
        text: &str,
        cancelled: &AtomicBool,
    ) -> Result<(), Error> {
        self.write_with(host, "", expected, text, cancelled)
    }

    /// `prefix` runs before the script; tests use it to point the scripts at
    /// a private path.
    pub(super) fn read_with(
        self,
        host: ScriptHost<'_>,
        prefix: &str,
        cancelled: &AtomicBool,
    ) -> Result<Option<String>, Error> {
        let script = format!("{prefix}{}", read_script(&self.find()));
        let output = run(host, &script, &[], cancelled)?;
        match output.strip_prefix(PRESENT.as_bytes()) {
            Some(text) => String::from_utf8(text.to_vec())
                .map(Some)
                .map_err(Error::RemoteUtf8),
            None if output.is_empty() => Ok(None),
            None => Err(Error::RemoteOutput),
        }
    }

    pub(super) fn write_with(
        self,
        host: ScriptHost<'_>,
        prefix: &str,
        expected: Option<&str>,
        text: &str,
        cancelled: &AtomicBool,
    ) -> Result<(), Error> {
        if text.len() as u64 > LIMIT {
            return Err(Error::RemoteTooLarge);
        }
        let script = write_script(&self.find(), expected.map(str::len));
        let input = [expected.unwrap_or("").as_bytes(), text.as_bytes()].concat();
        run(host, &format!("{prefix}{script}"), &input, cancelled).map(drop)
    }
}

fn run(
    host: ScriptHost<'_>,
    script: &str,
    input: &[u8],
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    match run_script(host, script, input, &mut output, LIMITS, cancelled) {
        Ok(_) => Ok(output),
        Err(sheprd_client::Error::ScriptOutputLimit) => Err(Error::RemoteTooLarge),
        Err(sheprd_client::Error::ScriptExit { status, .. })
            if status.code() == Some(CONFLICT_EXIT) =>
        {
            Err(Error::RemoteConflict)
        }
        Err(sheprd_client::Error::ScriptExit { status, .. })
            if status.code() == Some(UNSAFE_EXIT) =>
        {
            Err(Error::RemoteUnsafePath)
        }
        Err(sheprd_client::Error::ScriptExit { status, .. })
            if status.code() == Some(OUTDATED_EXIT) =>
        {
            Err(Error::RemoteOutdated)
        }
        Err(error) => Err(Error::Remote(error)),
    }
}

/// Prints nothing for a missing file, else a marker and the file. Symlinks and
/// non-regular files are refused, as the local editor refuses them.
fn read_script(find: &str) -> String {
    format!(
        // i18n: data
        r#"{find}
if [ -L "$path" ]; then exit {UNSAFE_EXIT}; fi
if [ ! -e "$path" ]; then exit 0; fi
if [ ! -f "$path" ]; then exit {UNSAFE_EXIT}; fi
printf '%s' {present}
exec cat "$path""#,
        present = shell_quote(PRESENT),
    )
}

/// Stdin holds the expected current text (`expected` bytes, `None` for no
/// file) followed by the replacement. The replacement goes to a private
/// temporary file beside the config and is renamed over it only while the
/// config still holds the expected text. Another writer can still slip in
/// between that comparison and the rename; Herdr itself takes no lock to honor.
fn write_script(find: &str, expected: Option<usize>) -> String {
    let check = match expected {
        None => format!(
            // i18n: data
            r#"if [ -e "$path" ] || [ -L "$path" ]; then exit {CONFLICT_EXIT}; fi
mv -f -- "$tmp" "$tmp.new" || exit 1"#
        ),
        Some(0) => format!(
            // i18n: data
            r#"if [ ! -f "$path" ] || [ -s "$path" ]; then exit {CONFLICT_EXIT}; fi
mv -f -- "$tmp" "$tmp.new" || exit 1"#
        ),
        // dd on a regular file reads whole blocks, so one block of exactly the
        // expected length splits the input without a byte-at-a-time copy.
        Some(length) => format!(
            // i18n: data
            r#"dd if="$tmp" of="$tmp.old" bs={length} count=1 2>/dev/null || exit 1
dd if="$tmp" of="$tmp.new" bs={length} skip=1 2>/dev/null || exit 1
if [ ! -f "$path" ] || ! cmp -s "$tmp.old" "$path"; then exit {CONFLICT_EXIT}; fi"#
        ),
    };
    format!(
        // i18n: data
        r#"umask 077
{find}
if [ -L "$path" ]; then exit {UNSAFE_EXIT}; fi
if [ -e "$path" ] && [ ! -f "$path" ]; then exit {UNSAFE_EXIT}; fi
dir=$(dirname -- "$path") || exit 1
mkdir -p -- "$dir" || exit 1
tmp=$(mktemp "$dir/.config.toml.XXXXXX") || exit 1
trap 'rm -f -- "$tmp" "$tmp.old" "$tmp.new"' EXIT
cat > "$tmp" || exit 1
{check}
mv -f -- "$tmp.new" "$path" || exit 1"#
    )
}

// The scripts run under the local `/bin/sh`, which `run_script` drives only on
// Linux and macOS.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn prefix(root: &std::path::Path) -> String {
        format!("XDG_CONFIG_HOME={}\n", shell_quote(&root.to_string_lossy()))
    }

    fn read(root: &std::path::Path) -> Result<Option<String>, Error> {
        HostFile::Sheprd.read_with(ScriptHost::Local, &prefix(root), &AtomicBool::new(false))
    }

    fn write(root: &std::path::Path, expected: Option<&str>, text: &str) -> Result<(), Error> {
        HostFile::Sheprd.write_with(
            ScriptHost::Local,
            &prefix(root),
            expected,
            text,
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn overrides_are_created_replaced_and_guarded() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("sheprd/config-gpui.local.toml");
        assert_eq!(read(root.path()).unwrap(), None);
        write(root.path(), None, "auto_pull = true\n").unwrap();
        assert_eq!(
            read(root.path()).unwrap().as_deref(),
            Some("auto_pull = true\n")
        );
        assert!(matches!(
            write(root.path(), Some("auto_pull = false\n"), "x = 1\n"),
            Err(Error::RemoteConflict)
        ));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "auto_pull = true\n"
        );
    }

    #[test]
    fn a_link_is_kept_and_its_file_written() {
        let root = tempfile::tempdir().unwrap();
        let dotfiles = root.path().join("dotfiles.toml");
        std::fs::write(&dotfiles, "a = 1\n").unwrap();
        let link = root.path().join("sheprd/config-gpui.local.toml");
        std::fs::create_dir(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("../dotfiles.toml", &link).unwrap();
        write(root.path(), Some("a = 1\n"), "a = 2\n").unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&dotfiles).unwrap(), "a = 2\n");

        std::fs::remove_file(&dotfiles).unwrap();
        assert!(matches!(read(root.path()), Err(Error::RemoteUnsafePath)));
    }

    #[test]
    fn settings_an_older_sheprd_left_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let managed = root.path().join("sheprd/config-gpui.toml");
        std::fs::create_dir(managed.parent().unwrap()).unwrap();
        let header = sheprd_client::settings_files::MANAGED_HEADER;
        std::fs::write(&managed, format!("{header}\ntheme = 'x'\n")).unwrap();
        assert_eq!(read(root.path()).unwrap(), None);
        std::fs::write(&managed, "theme = 'x'\n").unwrap();
        assert!(matches!(read(root.path()), Err(Error::RemoteOutdated)));
        assert!(matches!(
            write(root.path(), None, "x = 1\n"),
            Err(Error::RemoteOutdated)
        ));
    }
}
