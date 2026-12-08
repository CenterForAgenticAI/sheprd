//! Cross-platform installation recipes and bounded local runner for ACP
//! coding agents. Linux installs match `server_deploy::cloud_init`'s pinned
//! SHA-256 artifacts and `--ignore-scripts` npm packages into `$HOME/.local`.

use std::{
    io::{BufRead, BufReader},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{Agent, MAX_AGENT_DETAIL_BYTES};

use super::{Error, Result, search_path};

/// Hard wall-clock cap for one agent install job so a stalled download or
/// package manager never holds a slot indefinitely.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);

/// Prefix printed by install scripts to report structured step progress.
const STEP_PREFIX: &str = "SHEPRD_STEP:";

/// Whether Sheprd supports one-click installation of `agent`.
pub fn is_installable(agent: Agent) -> bool {
    matches!(
        agent,
        Agent::Claude
            | Agent::Codex
            | Agent::Copilot
            | Agent::Gemini
            | Agent::Kimi
            | Agent::Opencode
            | Agent::Pi
    )
}

/// Self-contained POSIX shell script that installs `agent` into `$HOME/.local`
/// without requiring `sudo`. Works on both Linux (pinned SHA-256 binaries +
/// Node fallback) and macOS (official installers + npm/uv).
pub fn unix_install_script(agent: Agent) -> Option<String> {
    if !is_installable(agent) {
        return None;
    }
    let preamble = r#"set -eu
export PATH="$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.npm-global/bin:$HOME/.volta/bin:$HOME/.bun/bin:$HOME/.local/share/mise/shims:$HOME/.asdf/shims:/opt/homebrew/bin:/usr/local/bin:$PATH"
mkdir -p "$HOME/.local/bin"
OS="$(uname -s)"
case "$(uname -m)" in
  x86_64|amd64) ARCH="x64"; UV_TRIPLE="x86_64-unknown-linux-gnu" ;;
  aarch64|arm64) ARCH="arm64"; UV_TRIPLE="aarch64-unknown-linux-gnu" ;;
  *) ARCH=""; UV_TRIPLE="" ;;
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
ensure_npm() {
  if command -v npm >/dev/null 2>&1; then
    return 0
  fi
  if [ "$OS" = "Linux" ] && [ -n "$ARCH" ]; then
    echo "SHEPRD_STEP:Installing Node.js…"
    local sha tgz
    sha="$( [ "$ARCH" = "x64" ] && echo c54118104acc524633b5abe106bbf44a53126ec8b4e5fa105cb92b5d7de8a1a1 || echo 8bd3dc69eee8f3f226315a80d7d1d4faccf217a4c8fae500168ac2e38f3bdba3 )"
    tgz="$(mktemp)"
    trap 'rm -f "$tgz"' EXIT
    fetch_verified "https://nodejs.org/dist/v22.23.5/node-v22.23.5-linux-${ARCH}.tar.gz" "$sha" "$tgz"
    tar -xzf "$tgz" -C "$HOME/.local" --strip-components=1
    rm -f "$tgz"
    trap - EXIT
    command -v npm >/dev/null 2>&1 && return 0
  fi
  if command -v mise >/dev/null 2>&1; then
    echo "SHEPRD_STEP:Installing Node.js via mise…"
    mise use -g node@lts
    command -v npm >/dev/null 2>&1 && return 0
  fi
  echo "Node.js (npm) is required on this computer to install this agent." >&2
  return 1
}
"#;

    let body = match agent {
        Agent::Claude => {
            r#"echo "SHEPRD_STEP:Installing Claude CLI…"
if ! command -v claude >/dev/null 2>&1; then
  if [ "$OS" = "Linux" ] && [ -n "$ARCH" ]; then
    CLAUDE_SHA="$( [ "$ARCH" = "x64" ] && echo a2df1f41bb00250992926420d0063f89b127cb81abdd284dbefb80c50ff1d026 || echo 50c305fcb8912851ce774429131d94ed6f84edbe3d8d0ed7a59dade5d893acc0 )"
    TMP="$(mktemp)"
    fetch_verified "https://downloads.claude.ai/claude-code-releases/2.1.332/linux-${ARCH}/claude" "$CLAUDE_SHA" "$TMP"
    install -m 0755 "$TMP" "$HOME/.local/bin/claude"
    rm -f "$TMP"
  elif command -v curl >/dev/null 2>&1; then
    installer="$(curl -fsSL https://claude.ai/install.sh)"
    printf '%s\n' "$installer" | bash
  else
    echo "curl is required to install Claude." >&2
    exit 1
  fi
fi
if command -v npm >/dev/null 2>&1; then
  echo "SHEPRD_STEP:Installing Claude ACP adapter…"
  npm install --ignore-scripts -g --prefix "$HOME/.local" @agentclientprotocol/claude-agent-acp@0.115.0 || true
fi
"#
        }
        Agent::Codex => {
            r#"ensure_npm
echo "SHEPRD_STEP:Installing Codex…"
npm install --ignore-scripts -g --prefix "$HOME/.local" @openai/codex@0.174.0 @agentclientprotocol/codex-acp@2.13.0
"#
        }
        Agent::Copilot => {
            r#"ensure_npm
echo "SHEPRD_STEP:Installing GitHub Copilot CLI…"
npm install --ignore-scripts -g --prefix "$HOME/.local" @github/copilot@1.0.121
"#
        }
        Agent::Gemini => {
            r#"ensure_npm
echo "SHEPRD_STEP:Installing Gemini CLI…"
npm install --ignore-scripts -g --prefix "$HOME/.local" @google/gemini-cli@0.72.0
"#
        }
        Agent::Pi => {
            r#"ensure_npm
echo "SHEPRD_STEP:Installing Pi…"
npm install --ignore-scripts -g --prefix "$HOME/.local" @mariozechner/pi-coding-agent@0.73.1 pi-acp@0.0.35
"#
        }
        Agent::Opencode => {
            r#"echo "SHEPRD_STEP:Installing OpenCode…"
if ! command -v opencode >/dev/null 2>&1; then
  if [ "$OS" = "Linux" ] && [ -n "$ARCH" ]; then
    OC_SHA="$( [ "$ARCH" = "x64" ] && echo 51a439e5522d4dd05c2ac8e97cf3cfddeffdc3d4116f644acb901741d940fdff || echo d9728b00903624972871c9c19d5c66a1851f8499d532c93666acf5a465454a5e )"
    TMP="$(mktemp)"
    fetch_verified "https://github.com/anomalyco/opencode/releases/download/v2.4.5/opencode-linux-${ARCH}.tar.gz" "$OC_SHA" "$TMP"
    tar -xzf "$TMP" -C "$HOME/.local/bin" opencode
    rm -f "$TMP"
  elif command -v curl >/dev/null 2>&1; then
    installer="$(curl -fsSL https://opencode.ai/install)"
    printf '%s\n' "$installer" | bash
  else
    ensure_npm
    npm install --ignore-scripts -g --prefix "$HOME/.local" opencode-ai
  fi
fi
"#
        }
        Agent::Kimi => {
            r#"echo "SHEPRD_STEP:Installing Kimi CLI…"
if ! command -v uv >/dev/null 2>&1; then
  if [ "$OS" = "Linux" ] && [ -n "$UV_TRIPLE" ]; then
    echo "SHEPRD_STEP:Installing uv…"
    UV_SHA="$( [ "$ARCH" = "x64" ] && echo f5721ccf97321af0b405ca7d615a830a332848e3dfb293bcd93e95c829ab37a9 || echo 0fde2c32458c8679c6abfd391a99a3c313527d777859ac2331aa9882bff0aa9e )"
    TMP="$(mktemp)"
    fetch_verified "https://github.com/astral-sh/uv/releases/download/0.13.13/uv-${UV_TRIPLE}.tar.gz" "$UV_SHA" "$TMP"
    tar -xzf "$TMP" -C "$HOME/.local/bin" --strip-components=1
    rm -f "$TMP"
  elif command -v brew >/dev/null 2>&1; then
    echo "SHEPRD_STEP:Installing uv via Homebrew…"
    brew install uv
  else
    echo "uv is required to install Kimi CLI." >&2
    exit 1
  fi
fi
uv tool install --python 3.12 'kimi-cli==1.52.0'
"#
        }
        Agent::Antigravity | Agent::Muse => return None,
    };

    Some(format!("{preamble}{body}"))
}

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
        let packages: &[&str] = match agent {
            Agent::Codex => &[
                "@openai/codex@0.174.0",
                "@agentclientprotocol/codex-acp@2.13.0",
            ],
            Agent::Copilot => &["@github/copilot@1.0.121"],
            Agent::Gemini => &["@google/gemini-cli@0.72.0"],
            Agent::Pi => &["@mariozechner/pi-coding-agent@0.73.1", "pi-acp@0.0.35"],
            Agent::Opencode => &["opencode-ai"],
            Agent::Claude | Agent::Kimi | Agent::Antigravity | Agent::Muse => {
                return Err(Error::CannotInstall(agent.name()));
            }
        };
        let mut cmd = crate::new_command("npm");
        cmd.args(["install", "--ignore-scripts", "-g"])
            .args(packages);
        cmd
    };

    crate::login_env::apply(&mut cmd);
    cmd.env("PATH", &path)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    on_step(format!("Installing {}…", agent.display_name()));

    let mut child = cmd.spawn().map_err(|source| Error::Spawn {
        program: agent.name().to_owned(),
        source,
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let last_error = Arc::new(Mutex::new(String::new()));
    let step_cb = Arc::new(on_step);

    let out_handle = stdout.map(|stream| {
        let cb = Arc::clone(&step_cb);
        let err_tail = Arc::clone(&last_error);
        thread::spawn(move || {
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
        })
    });

    let err_handle = stderr.map(|stream| {
        let err_tail = Arc::clone(&last_error);
        thread::spawn(move || {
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
        })
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() >= INSTALL_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(Error::InstallTimedOut(INSTALL_TIMEOUT.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(source) => {
                break Err(Error::Spawn {
                    program: agent.name().to_owned(),
                    source,
                });
            }
        }
    };

    if let Some(h) = out_handle {
        let _ = h.join();
    }
    if let Some(h) = err_handle {
        let _ = h.join();
    }

    let exit = status?;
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
