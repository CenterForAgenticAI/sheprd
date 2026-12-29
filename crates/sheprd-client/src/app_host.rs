//! Whether the Sheprd app runs on a host, and starting it there: on this
//! computer for `sheprd app start` and the service that keeps it running, or
//! over SSH for a device's menu. One script does both, through the installed
//! app's own `status` command, so it works with hosts on older versions.

use crate::{Error, Result, ScriptHost, ScriptLimits, SshOrigin, run_script_from, shell_quote};
use std::{path::Path, sync::atomic::AtomicBool, time::Duration};

/// A word of output, and longer than the script's own wait for the app.
const LIMITS: ScriptLimits = ScriptLimits {
    output: 1024,
    idle: Duration::from_secs(45),
};

/// What a host says of its Sheprd app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppState {
    Running,
    /// Installed, with a desktop session to open in.
    Stopped,
    /// Installed, but nobody is signed in to a desktop it could open in.
    NoDesktop,
    /// No Sheprd app found.
    Missing,
}

impl AppState {
    fn parse(text: &str) -> Option<Self> {
        Some(match text.trim() {
            "running" => Self::Running,
            "stopped" => Self::Stopped,
            "no-desktop" => Self::NoDesktop,
            "missing" => Self::Missing,
            _ => return None,
        })
    }
}

/// Finds the app, `$app` when given, and defines `running` and `desktop`.
/// `status` exits 3 only when no app answers its control socket.
///
/// The user manager's environment, not the caller's, says which desktop is
/// up: neither SSH nor a service started at boot has one of its own.
const COMMON: &str = r#"
mac=
[ "$(uname -s)" = Darwin ] && mac=1
if [ -z "$app" ]; then
  if [ -n "$mac" ]; then
    set -- "$HOME/Applications/Sheprd.app/Contents/MacOS/sheprd" /Applications/Sheprd.app/Contents/MacOS/sheprd "$(command -v sheprd || true)"
  else
    set -- "$(command -v sheprd || true)" "$HOME/.local/bin/sheprd" "$HOME/.nix-profile/bin/sheprd" /usr/bin/sheprd
  fi
  for candidate do
    if [ -f "$candidate" ] && [ -x "$candidate" ]; then app=$candidate; break; fi
  done
fi
if [ ! -x "$app" ]; then echo missing; exit 0; fi
if [ -z "$mac" ]; then
  XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
  export XDG_RUNTIME_DIR
fi
running() {
  "$app" status --json </dev/null >/dev/null 2>&1
  [ $? -ne 3 ]
}
desktop() {
  if [ -n "$mac" ]; then
    [ "$(stat -f %Su /dev/console)" = "$(id -un)" ]
    return
  fi
  vars=$(systemctl --user show-environment 2>/dev/null) || return 1
  wayland=$(printf '%s\n' "$vars" | sed -n 's/^WAYLAND_DISPLAY=//p')
  case "$wayland" in
    '') ;;
    /*) [ -S "$wayland" ] && return 0 ;;
    *) [ -S "$XDG_RUNTIME_DIR/$wayland" ] && return 0 ;;
  esac
  display=$(printf '%s\n' "$vars" | sed -n 's/^DISPLAY=://p')
  display=${display%%.*}
  [ -n "$display" ] && [ -S "/tmp/.X11-unix/X$display" ]
}
if running; then echo running; exit 0; fi
if ! desktop; then echo no-desktop; exit 0; fi
"#;

/// Opens the app and waits until it answers. On Linux it gets a unit of its
/// own, with the desktop's environment, and `KillMode=process` leaves the
/// daemons it started running once it exits.
const START: &str = r#"
if [ -n "$mac" ]; then
  case "$app" in
    */Contents/MacOS/*) open -g "${app%/Contents/MacOS/*}" || exit 1 ;;
    *) open -g -b so.pen.herdr-gpui || exit 1 ;;
  esac
else
  systemd-run --user --collect --quiet --property=KillMode=process --description=Sheprd -- "$app" </dev/null >/dev/null || exit 1
fi
tries=0
while [ "$tries" -lt 40 ]; do
  sleep 0.5
  if running; then echo running; exit 0; fi
  tries=$((tries + 1))
done
echo 'Sheprd did not answer within 20 seconds of starting' >&2
exit 1
"#;

fn script(app: Option<&str>, start: bool) -> String {
    let app = shell_quote(app.unwrap_or_default());
    let end = if start { START } else { "echo stopped\n" };
    format!("app={app}\n{COMMON}{end}")
}

/// Whether the app runs on `host`. Blocking: call on a worker.
#[track_caller]
pub fn state(host: ScriptHost<'_>, app: Option<&Path>, stop: &AtomicBool) -> Result<AppState> {
    run(SshOrigin::here(), host, app, false, stop)
}

/// Starts the app on `host` unless it runs, and waits until it answers.
/// Returns why nothing was started otherwise. Blocking: call on a worker.
#[track_caller]
pub fn start(host: ScriptHost<'_>, app: Option<&Path>, stop: &AtomicBool) -> Result<AppState> {
    run(SshOrigin::here(), host, app, true, stop)
}

fn run(
    origin: SshOrigin,
    host: ScriptHost<'_>,
    app: Option<&Path>,
    start: bool,
    stop: &AtomicBool,
) -> Result<AppState> {
    let app = app.map(Path::to_string_lossy);
    let script = script(app.as_deref(), start);
    let mut output = Vec::new();
    run_script_from(
        origin,
        host,
        &script,
        std::io::empty(),
        &mut output,
        LIMITS,
        stop,
    )?;
    AppState::parse(&String::from_utf8_lossy(&output)).ok_or_else(|| {
        Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "unexpected answer about the Sheprd app",
        ))
    })
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests;
