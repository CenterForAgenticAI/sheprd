//! Cross-platform installation recipes and bounded local runner for ACP
//! coding agents. Every binary download is verified against a pinned SHA-256
//! digest, and npm packages are pinned and installed with `--ignore-scripts`.
//! No unpinned remote install script is ever piped into a shell.

use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{Agent, MAX_AGENT_DETAIL_BYTES};

use crate::agent_manage::{Error, Result, search_path};
use moonkit_agents::{Adapter, Arch, Binary, Layout, Libc, Npm, Package, Recipe, Target};

/// Hard wall-clock cap for one agent install job so a stalled download or
/// package manager never holds a slot indefinitely.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);

/// Prefix printed by install scripts to report structured step progress.
const STEP_PREFIX: &str = "SHEPRD_STEP:";

/// Whether Sheprd supports one-click installation of `agent` on a Unix host
/// (Linux x64/arm64 or macOS arm64/x64).
pub fn is_installable_unix(agent: Agent) -> bool {
    agent
        .entry()
        .and_then(|entry| entry.unix_recipe())
        .is_some()
}

/// Windows offers only pinned system npm recipes.
pub fn is_installable(agent: Agent) -> bool {
    if cfg!(windows) {
        matches!(
            agent.entry().and_then(|entry| entry.windows_recipe()),
            Some(Recipe::Npm {
                npm: Npm::System,
                ..
            })
        )
    } else {
        is_installable_unix(agent)
    }
}

fn npm_spec(package: &Package) -> String {
    format!("{}@{}", package.name, package.version)
}

fn npm_install(packages: &[Package]) -> String {
    let specs = packages
        .iter()
        .map(npm_spec)
        .map(|spec| crate::shell_quote(&spec))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        r#"npm {} --prefix "$HOME/.local" {specs}"#,
        Npm::INSTALL_ARGS.join(" ")
    )
}

/// Select on the target host, including when an SSH host differs from this
/// computer. Only a missing program needs a supported, verified download.
fn bootstrap(binary: Binary, label: &str) -> Option<String> {
    let program = binary.program();
    let mut script = format!(
        r#"if ! command -v {program} >/dev/null 2>&1; then
"#
    );
    if binary == Binary::Antigravity {
        script.push_str(r#"  if [ "$OS" = "Linux" ] && { [ -f /lib/libc.musl-x86_64.so.1 ] || [ -f /lib/libc.musl-aarch64.so.1 ]; }; then
    echo "Antigravity needs a Linux distribution with glibc." >&2
    exit 1
  fi
"#);
    }
    script.push_str("  case \"$OS/$ARCH\" in\n");
    for (os, arch, target) in [
        ("Linux", "x64", Target::Linux(Arch::X64, Libc::Glibc)),
        ("Linux", "arm64", Target::Linux(Arch::Arm64, Libc::Glibc)),
        ("Darwin", "arm64", Target::Darwin(Arch::Arm64)),
        ("Darwin", "x64", Target::Darwin(Arch::X64)),
    ] {
        let Some(file) = binary.download(target) else {
            continue;
        };
        let unpack = match file.layout {
            Layout::Executable => {
                format!(r#"install -m 0755 "$TMP/file" "$HOME/.local/bin/{program}""#)
            }
            Layout::TarMember(name) => {
                let member = crate::shell_quote(&name);
                format!(
                    r#"tar -xzf "$TMP/file" -C "$TMP" {member}
      install -m 0755 "$TMP"/{member} "$HOME/.local/bin/{program}""#
                )
            }
            Layout::ZipMember(name) => format!(
                r#"unzip -o -j "$TMP/file" {} -d "$HOME/.local/bin" >/dev/null
      chmod 0755 "$HOME/.local/bin/{program}""#,
                crate::shell_quote(name)
            ),
            Layout::TarPrefix => {
                r#"tar -xzf "$TMP/file" -C "$HOME/.local" --strip-components=1"#.into()
            }
            Layout::TarBin => {
                r#"tar -xzf "$TMP/file" -C "$HOME/.local/bin" --strip-components=1"#.into()
            }
            _ => return None,
        };
        let url = crate::shell_quote(&file.url);
        let sha = crate::shell_quote(file.sha256);
        script.push_str(&format!(
            r#"    {os}/{arch})
      TMP="$(mktemp -d)"
      trap 'rm -rf "$TMP"' EXIT
      fetch_verified {url} {sha} "$TMP/file"
      {unpack}
      rm -rf "$TMP"
      trap - EXIT
      ;;
"#
        ));
    }
    let failure = if binary == Binary::Node {
        "Node.js (npm) is required on this computer to install this agent.".to_owned()
    } else {
        format!("No pinned {label} binary is available for ${{OS}}/${{ARCH:-unknown}}.")
    };
    script.push_str(&format!(
        r#"    *) echo "{failure}" >&2; exit 1 ;;
  esac
fi
"#
    ));
    Some(script)
}

/// Self-contained POSIX script for the local or remote host. Installation
/// policy, progress, verification and process supervision stay in Sheprd.
pub fn unix_install_script(agent: Agent) -> Option<String> {
    let recipe = agent.entry()?.unix_recipe()?;
    let mut script = String::from(PREAMBLE);
    let label = match agent {
        Agent::Claude => "Claude CLI",
        Agent::Copilot => "GitHub Copilot CLI",
        Agent::Gemini => "Gemini CLI",
        Agent::Kimi => "Kimi CLI",
        _ => agent.display_name(),
    };
    let step = format!("echo \"{STEP_PREFIX}Installing {label}…\"\n");
    match recipe {
        Recipe::Npm {
            npm: Npm::BootstrapLocal,
            packages,
        } => {
            script.push_str("if ! command -v npm >/dev/null 2>&1; then echo 'SHEPRD_STEP:Installing Node.js…'; fi\n");
            script.push_str(&bootstrap(Binary::Node, "Node.js")?);
            script.push_str(&step);
            script.push_str(&npm_install(packages));
            script.push('\n');
        }
        Recipe::Native { binary, adapter } => {
            script.push_str(&step);
            script.push_str(&bootstrap(binary, agent.display_name())?);
            if let Some(adapter) = adapter {
                let Adapter::BestEffort(package) = adapter else {
                    return None;
                };
                let name = agent.display_name();
                let install = npm_install(&[package]);
                script.push_str(&format!(
                    r#"if command -v npm >/dev/null 2>&1; then
  echo "{STEP_PREFIX}Installing {name} ACP adapter…"
  {install} || true
fi
"#
                ));
            }
        }
        Recipe::UvTool { python, package } => {
            script.push_str(&step);
            script.push_str(
                "if ! command -v uv >/dev/null 2>&1; then echo 'SHEPRD_STEP:Installing uv…'; fi\n",
            );
            script.push_str(&bootstrap(Binary::Uv, "uv")?);
            let spec = crate::shell_quote(&format!("{}=={}", package.name, package.version));
            script.push_str(&format!("uv tool install --python {python} {spec}\n"));
        }
        _ => return None,
    }
    Some(script)
}

const PREAMBLE: &str = r#"set -eu
export PATH="$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.npm-global/bin:$HOME/.volta/bin:$HOME/.bun/bin:$HOME/.local/share/mise/shims:$HOME/.asdf/shims:/opt/homebrew/bin:/usr/local/bin:$PATH"
mkdir -p "$HOME/.local/bin"
OS="$(uname -s)"
case "$(uname -m)" in
  x86_64|amd64) ARCH="x64" ;;
  aarch64|arm64) ARCH="arm64" ;;
  *) ARCH="" ;;
esac
sha_check() {
  local sha="$1" file="$2"
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s  %s\n' "$sha" "$file" | sha256sum -c - >/dev/null 2>&1
  elif command -v shasum >/dev/null 2>&1; then
    printf '%s  %s\n' "$sha" "$file" | shasum -a 256 -c - >/dev/null 2>&1
  else
    return 1
  fi
}
fetch_verified() {
  local url="$1" sha="$2" dst="$3"
  [ -n "$sha" ] && curl -fsSL "$url" -o "$dst" && sha_check "$sha" "$dst"
}
"#;

/// Runs the local installation for `agent` synchronously on the calling worker
/// thread, reporting live step labels via `on_step`.
pub fn install_agent_local(
    agent: Agent,
    on_step: impl Fn(String) + Send + Sync + 'static,
) -> Result<()> {
    if !is_installable(agent) {
        return Err(Error::CannotInstall(agent.name()));
    }
    let home = std::env::home_dir();
    let path = search_path(std::env::var_os("PATH").as_deref(), home.as_deref());

    #[cfg(unix)]
    let mut cmd = {
        let script = unix_install_script(agent).ok_or(Error::CannotInstall(agent.name()))?;
        let mut cmd = crate::new_command("/bin/sh");
        cmd.arg("-c").arg(script);
        cmd
    };

    #[cfg(windows)]
    let mut cmd = {
        let Some(Recipe::Npm {
            npm: Npm::System,
            packages,
        }) = agent.entry().and_then(|entry| entry.windows_recipe())
        else {
            return Err(Error::CannotInstall(agent.name()));
        };
        let mut cmd = crate::new_command("npm");
        cmd.args(Npm::INSTALL_ARGS)
            .args(packages.iter().map(npm_spec));
        cmd
    };

    crate::login_env::apply(&mut cmd);
    cmd.env("PATH", &path).env("NO_COLOR", "1");

    on_step(format!("Installing {}…", agent.display_name()));
    run_bounded_command(cmd, agent.name(), INSTALL_TIMEOUT, on_step)
}

/// Runs `cmd` in its own process group (on Unix) with a hard wall-clock timeout
/// so any stalled child process tree is killed cleanly without leaving stdout
/// or stderr reader threads blocked.
pub(crate) fn run_bounded_command(
    mut cmd: Command,
    program_label: &str,
    timeout: Duration,
    on_step: impl Fn(String) + Send + Sync + 'static,
) -> Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let mut child = cmd.spawn().map_err(|source| Error::Spawn {
        program: program_label.to_owned(),
        source,
    })?;

    let child_id = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let last_error = Arc::new(Mutex::new(String::new()));
    let step_cb = Arc::new(on_step);

    let (out_handle, out_done) = match stdout {
        Some(stream) => {
            let cb = Arc::clone(&step_cb);
            let err_tail = Arc::clone(&last_error);
            let (tx, rx) = mpsc::sync_channel(1);
            let handle = thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    let trimmed = line.trim();
                    if let Some(step) = trimmed.strip_prefix(STEP_PREFIX) {
                        let msg = step.trim();
                        if !msg.is_empty() {
                            cb(msg.to_owned());
                        }
                    } else if !trimmed.is_empty() {
                        let mut guard = err_tail.lock().unwrap_or_else(PoisonError::into_inner);
                        *guard = trimmed.chars().take(MAX_AGENT_DETAIL_BYTES).collect();
                    }
                    line.clear();
                }
                let _ = tx.send(());
            });
            (Some(handle), Some(rx))
        }
        None => (None, None),
    };

    let (err_handle, err_done) = match stderr {
        Some(stream) => {
            let err_tail = Arc::clone(&last_error);
            let (tx, rx) = mpsc::sync_channel(1);
            let handle = thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let mut guard = err_tail.lock().unwrap_or_else(PoisonError::into_inner);
                        *guard = trimmed.chars().take(MAX_AGENT_DETAIL_BYTES).collect();
                    }
                    line.clear();
                }
                let _ = tx.send(());
            });
            (Some(handle), Some(rx))
        }
        None => (None, None),
    };

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                kill_process_tree(&mut child);
                break Err(Error::InstallTimedOut(timeout.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(source) => {
                kill_process_tree(&mut child);
                break Err(Error::Spawn {
                    program: program_label.to_owned(),
                    source,
                });
            }
        }
    };

    let exit = match status {
        Ok(exit) => exit,
        Err(error) => {
            // Process tree was killed; detach reader threads if any grandchild
            // outside the process group somehow inherited a pipe fd so we never
            // stall an install slot.
            drop(out_handle);
            drop(err_handle);
            return Err(error);
        }
    };

    // Keep the wall-clock deadline active while draining stdout/stderr so a
    // wrapper that exits while a background grandchild holds a pipe open cannot
    // leave the caller stuck until restart.
    for done in [out_done, err_done].into_iter().flatten() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if matches!(
            done.recv_timeout(remaining),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            kill_process_group_id(child_id);
            drop(out_handle);
            drop(err_handle);
            return Err(Error::InstallTimedOut(timeout.as_secs()));
        }
    }

    if let Some(h) = out_handle {
        let _ = h.join();
    }
    if let Some(h) = err_handle {
        let _ = h.join();
    }

    if exit.success() {
        Ok(())
    } else {
        let detail = last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let message = if detail.is_empty() {
            format!("exited with status {}", exit.code().unwrap_or(-1))
        } else {
            detail
        };
        Err(Error::InstallFailed(message))
    }
}

fn kill_process_group_id(child_id: u32) {
    #[cfg(unix)]
    if let Ok(raw) = i32::try_from(child_id)
        && let Some(pid) = rustix::process::Pid::from_raw(raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = child_id;
}

fn kill_process_tree(child: &mut std::process::Child) {
    kill_process_group_id(child.id());
    let _ = child.kill();
    let _ = child.wait();
}
