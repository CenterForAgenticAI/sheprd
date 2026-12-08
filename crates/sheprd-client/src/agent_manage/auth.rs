//! Headless authentication helpers and passive sign-in detection for ACP
//! coding agents so phones and desktops can sign into any agent on a host
//! without a local browser on that host.

use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use sheprd_chat_protocol::{
    Agent, AuthMethodKind, AuthOption, AuthPrompt, AuthState, MAX_AUTH_CODE_BYTES,
};

use super::{Error, Result, find_program};

const OUTPUT_LINE_LIMIT: usize = 400;

/// Events emitted by an active headless login subprocess.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthEvent {
    Progress {
        url: Option<String>,
        user_code: Option<String>,
        instructions: String,
        expects_code: bool,
    },
    Succeeded,
    Failed(String),
}

/// Manages one active agent sign-in flow (either API key entry or a headless
/// CLI login subprocess streaming OAuth URLs / device codes).
pub struct AuthRunner {
    pub agent: Agent,
    pub method_id: String,
    events: Receiver<AuthEvent>,
    stdin: Option<Arc<Mutex<ChildStdin>>>,
    child: Option<Arc<Mutex<Child>>>,
}

impl Drop for AuthRunner {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AuthRunner {
    /// Creates an in-memory runner waiting for the user to submit an API key.
    pub fn api_key(agent: Agent) -> Self {
        let (_tx, rx) = unbounded();
        Self {
            agent,
            method_id: "api_key".to_owned(),
            events: rx,
            stdin: None,
            child: None,
        }
    }

    /// Spawns the agent's headless sign-in CLI and streams extracted OAuth URLs
    /// and device codes back through [`Self::drain`].
    pub fn spawn_cli(
        agent: Agent,
        method_id: &str,
        cwd: &Path,
        search_path: Option<&OsStr>,
    ) -> Result<Self> {
        let spec = login_command(agent, method_id)
            .ok_or_else(|| Error::NoLoginCommand(agent.display_name()))?;
        let program_path = find_program(spec.program, search_path)
            .map(|p| p.into_os_string())
            .unwrap_or_else(|| spec.program.into());
        let mut cmd = build_login_command(&program_path, spec.args);
        cmd.current_dir(cwd);
        if let Some(path) = search_path {
            cmd.env("PATH", path);
        }
        Self::spawn_command(agent, method_id, cmd, spec.expects_code, spec.program)
    }

    /// Spawns a pre-built login command (for example, one wrapped over SSH via
    /// [`remote_login_script`]) and streams extracted OAuth URLs and device
    /// codes through [`Self::drain`].
    pub fn spawn_command(
        agent: Agent,
        method_id: &str,
        mut cmd: std::process::Command,
        expects_code: bool,
        program_label: &str,
    ) -> Result<Self> {
        let (tx, rx) = unbounded();
        cmd.env("NO_BROWSER", "true")
            .env("BROWSER", "echo")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|source| Error::Spawn {
            program: program_label.to_owned(),
            source,
        })?;
        let stdin = child.stdin.take().map(|s| Arc::new(Mutex::new(s)));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(child));

        let shared_state = Arc::new(Mutex::new(ExtractedAuth::new(expects_code)));
        if let Some(out) = stdout {
            spawn_reader(
                "acp-auth-out",
                agent,
                out,
                tx.clone(),
                Arc::clone(&shared_state),
            );
        }
        if let Some(err) = stderr {
            spawn_reader(
                "acp-auth-err",
                agent,
                err,
                tx.clone(),
                Arc::clone(&shared_state),
            );
        }
        let waiter_child = Arc::clone(&child_arc);
        let waiter_state = Arc::clone(&shared_state);
        let _ = thread::Builder::new()
            .name("acp-auth-wait".to_owned())
            .spawn(move || {
                let status = loop {
                    let poll = waiter_child
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .try_wait();
                    match poll {
                        Ok(Some(status)) => break Ok(status),
                        Ok(None) => thread::sleep(Duration::from_millis(100)),
                        Err(error) => break Err(error),
                    }
                };
                match status {
                    Ok(exit) if exit.success() => {
                        let _ = tx.send(AuthEvent::Succeeded);
                    }
                    Ok(exit) => {
                        let detail = waiter_state
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .last_line
                            .clone();
                        let msg = if detail.is_empty() {
                            format!("Sign-in exited with status {}", exit.code().unwrap_or(-1))
                        } else {
                            detail
                        };
                        let _ = tx.send(AuthEvent::Failed(msg));
                    }
                    Err(error) => {
                        let _ = tx.send(AuthEvent::Failed(error.to_string()));
                    }
                }
            });

        Ok(Self {
            agent,
            method_id: method_id.to_owned(),
            events: rx,
            stdin,
            child: Some(child_arc),
        })
    }

    pub fn drain(&self) -> Vec<AuthEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            out.push(event);
        }
        out
    }

    pub fn send_input(&self, line: &str) -> Result<()> {
        let Some(stdin) = &self.stdin else {
            return Err(Error::NoStdin);
        };
        let mut guard = stdin.lock().unwrap_or_else(PoisonError::into_inner);
        writeln!(guard, "{line}").map_err(Error::SendInput)?;
        let _ = guard.flush();
        Ok(())
    }

    pub fn stop(&mut self) {
        self.stdin = None;
        if let Some(child) = self.child.take() {
            let mut guard = child.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }
}

struct LoginSpec {
    program: &'static str,
    args: &'static [&'static str],
    expects_code: bool,
}

fn login_command(agent: Agent, method_id: &str) -> Option<LoginSpec> {
    match (agent, method_id) {
        (Agent::Claude, "oauth") => Some(LoginSpec {
            program: "claude",
            args: &["auth", "login"],
            expects_code: true,
        }),
        (Agent::Codex, "device_auth") => Some(LoginSpec {
            program: "codex",
            args: &["login", "--device-auth"],
            expects_code: false,
        }),
        (Agent::Copilot, "device_auth") => Some(LoginSpec {
            program: "copilot",
            args: &["login"],
            expects_code: false,
        }),
        (Agent::Gemini, "oauth") => Some(LoginSpec {
            program: "gemini",
            args: &[],
            expects_code: true,
        }),
        (Agent::Kimi, "device_auth") => Some(LoginSpec {
            program: "kimi",
            args: &["login"],
            expects_code: false,
        }),
        (Agent::Muse, "oauth") => Some(LoginSpec {
            program: "muse",
            args: &["login"],
            expects_code: true,
        }),
        (Agent::Antigravity, "oauth") => Some(LoginSpec {
            program: "agy",
            args: &["acp", "--login"],
            expects_code: false,
        }),
        (Agent::Opencode, "oauth") => Some(LoginSpec {
            program: "opencode",
            args: &["auth", "login"],
            expects_code: true,
        }),
        _ => None,
    }
}

/// POSIX shell script that runs `agent`'s headless login command on a remote
/// Unix host, wrapping with `/usr/bin/script` on Linux when present so CLIs
/// still emit OAuth/device URLs without a local TTY.
pub fn remote_login_script(agent: Agent, method_id: &str) -> Option<(String, bool)> {
    let spec = login_command(agent, method_id)?;
    let mut quoted = crate::shell_quote(spec.program);
    for arg in spec.args {
        quoted.push(' ');
        quoted.push_str(&crate::shell_quote(arg));
    }
    let inner = crate::shell_quote(&quoted);
    let script = format!(
        "export PATH=\"$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.npm-global/bin:$HOME/.volta/bin:$HOME/.bun/bin:$HOME/.local/share/mise/shims:$HOME/.asdf/shims:/opt/homebrew/bin:/usr/local/bin:$PATH\"\n\
         export NO_BROWSER=true BROWSER=echo NO_COLOR=1 CLICOLOR=0 TERM=dumb\n\
         if [ \"$(uname -s)\" = Linux ] && [ -x /usr/bin/script ]; then\n\
           exec /usr/bin/script -qefc {inner} /dev/null\n\
         else\n\
           exec {quoted}\n\
         fi\n"
    );
    Some((script, spec.expects_code))
}

/// POSIX shell script that reads an API key value from stdin and stores
/// `KEY=VALUE` privately (`0600`) in `~/.herdr/agent-env/<agent>.env` on a
/// remote Unix host, keeping the secret out of command arguments.
pub fn remote_save_api_key_script(agent: Agent, key_name: &str) -> String {
    let file = format!("{}.env", agent.name());
    format!(
        "set -eu\n\
         umask 077\n\
         IFS= read -r KEY_VAL\n\
         [ -n \"$KEY_VAL\" ] || {{ echo 'Empty API key' >&2; exit 1; }}\n\
         DIR=\"$HOME/.herdr/agent-env\"\n\
         FILE=\"$DIR/{file}\"\n\
         mkdir -p \"$DIR\"\n\
         chmod 700 \"$DIR\"\n\
         TMP=\"$(mktemp \"$DIR/.tmp.XXXXXX\")\"\n\
         trap 'rm -f \"$TMP\"' EXIT\n\
         if [ -f \"$FILE\" ]; then\n\
           grep -v '^{key_name}=' \"$FILE\" > \"$TMP\" || true\n\
         fi\n\
         printf '%s=%s\\n' '{key_name}' \"$KEY_VAL\" >> \"$TMP\"\n\
         chmod 600 \"$TMP\"\n\
         mv \"$TMP\" \"$FILE\"\n\
         trap - EXIT\n"
    )
}

/// Builds a command wrapped in `script` on Linux when available so CLIs that
/// check `isatty` still print their interactive OAuth/device URLs.
fn build_login_command(program: &OsStr, args: &[&str]) -> std::process::Command {
    #[cfg(target_os = "linux")]
    if Path::new("/usr/bin/script").exists() {
        let mut quoted = crate::shell_quote(&program.to_string_lossy());
        for arg in args {
            quoted.push(' ');
            quoted.push_str(&crate::shell_quote(arg));
        }
        let mut cmd = crate::new_command("/usr/bin/script");
        cmd.args(["-qefc", &quoted, "/dev/null"]);
        return cmd;
    }
    let mut cmd = crate::new_command(program);
    cmd.args(args);
    cmd
}

struct ExtractedAuth {
    url: Option<String>,
    user_code: Option<String>,
    expects_code: bool,
    last_line: String,
}

impl ExtractedAuth {
    fn new(expects_code: bool) -> Self {
        Self {
            url: None,
            user_code: None,
            expects_code,
            last_line: String::new(),
        }
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(
    name: &str,
    agent: Agent,
    stream: R,
    tx: Sender<AuthEvent>,
    shared: Arc<Mutex<ExtractedAuth>>,
) {
    let _ = thread::Builder::new().name(name.to_owned()).spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let Ok(read) = reader.read_until(b'\n', &mut buf) else {
                break;
            };
            if read == 0 {
                break;
            }
            let raw = String::from_utf8_lossy(&buf);
            for segment in raw.split('\r') {
                let clean = strip_ansi(segment).trim().to_owned();
                if clean.is_empty() {
                    continue;
                }
                let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
                guard.last_line = clean.chars().take(OUTPUT_LINE_LIMIT).collect();
                let mut changed = false;
                if let Some(url) = extract_url_for_agent(agent, &clean)
                    && guard.url.as_deref() != Some(url.as_str())
                {
                    guard.url = Some(url);
                    changed = true;
                }
                if let Some(code) = extract_device_code(&clean)
                    && guard.user_code.as_deref() != Some(code.as_str())
                {
                    guard.user_code = Some(code);
                    changed = true;
                }
                if clean.to_ascii_lowercase().contains("paste")
                    && clean.to_ascii_lowercase().contains("code")
                {
                    guard.expects_code = true;
                    changed = true;
                }
                if changed {
                    let instructions = match (&guard.url, &guard.user_code) {
                        (Some(_), Some(code)) => format!(
                            "Open the sign-in link and enter code {code}. Sign-in will complete automatically."
                        ),
                        (Some(_), None) if guard.expects_code => {
                            "Open the sign-in link, finish signing in, and paste the code below if prompted."
                                .to_owned()
                        }
                        (Some(_), None) => {
                            "Open the sign-in link in your browser to finish signing in."
                                .to_owned()
                        }
                        _ => guard.last_line.clone(),
                    };
                    let _ = tx.send(AuthEvent::Progress {
                        url: guard.url.clone(),
                        user_code: guard.user_code.clone(),
                        instructions,
                        expects_code: guard.expects_code,
                    });
                }
            }
        }
    });
}

/// Builds the initial [`AuthPrompt`] for an agent that needs sign-in.
pub fn prompt_for(agent: Agent, message: String) -> AuthPrompt {
    AuthPrompt {
        agent: agent.name().to_owned(),
        agent_name: agent.display_name().to_owned(),
        methods: methods_for(agent),
        state: AuthState::Required { message },
    }
}

/// Returns the supported headless sign-in methods for `agent`.
pub fn methods_for(agent: Agent) -> Vec<AuthOption> {
    let api_opt = |env_name: &str, provider: &str| AuthOption {
        id: "api_key".to_owned(),
        name: format!("Use {provider} API Key"),
        description: Some(format!("Saves {env_name} securely on this computer.")),
        kind: AuthMethodKind::ApiKey,
    };
    match agent {
        Agent::Claude => vec![
            AuthOption {
                id: "oauth".to_owned(),
                name: "Sign in with Claude".to_owned(),
                description: Some("Opens Claude sign-in in your browser.".to_owned()),
                kind: AuthMethodKind::OAuth,
            },
            api_opt("ANTHROPIC_API_KEY", "Anthropic"),
        ],
        Agent::Codex => vec![
            AuthOption {
                id: "device_auth".to_owned(),
                name: "Sign in with ChatGPT (Device Code)".to_owned(),
                description: Some("Shows a short code to approve in your browser.".to_owned()),
                kind: AuthMethodKind::DeviceCode,
            },
            api_opt("OPENAI_API_KEY", "OpenAI"),
        ],
        Agent::Copilot => vec![
            AuthOption {
                id: "device_auth".to_owned(),
                name: "Sign in with GitHub (Device Code)".to_owned(),
                description: Some("Shows a one-time GitHub device code.".to_owned()),
                kind: AuthMethodKind::DeviceCode,
            },
            api_opt("GITHUB_TOKEN", "GitHub"),
        ],
        Agent::Gemini => vec![
            AuthOption {
                id: "oauth".to_owned(),
                name: "Sign in with Google".to_owned(),
                description: Some("Opens Google sign-in and accepts the auth code.".to_owned()),
                kind: AuthMethodKind::OAuth,
            },
            api_opt("GEMINI_API_KEY", "Gemini"),
        ],
        Agent::Kimi => vec![
            AuthOption {
                id: "device_auth".to_owned(),
                name: "Sign in with Kimi".to_owned(),
                description: Some("Starts Kimi device-code login.".to_owned()),
                kind: AuthMethodKind::DeviceCode,
            },
            api_opt("KIMI_API_KEY", "Kimi"),
        ],
        Agent::Opencode => vec![
            api_opt("ANTHROPIC_API_KEY", "Anthropic / OpenAI"),
            AuthOption {
                id: "oauth".to_owned(),
                name: "Run OpenCode Login".to_owned(),
                description: Some("Starts opencode auth login on this computer.".to_owned()),
                kind: AuthMethodKind::OAuth,
            },
        ],
        Agent::Pi => vec![api_opt("ANTHROPIC_API_KEY", "Anthropic / OpenAI")],
        Agent::Antigravity => vec![AuthOption {
            id: "oauth".to_owned(),
            name: "Sign in with Google".to_owned(),
            description: Some("Opens Antigravity sign-in.".to_owned()),
            kind: AuthMethodKind::OAuth,
        }],
        Agent::Muse => vec![
            AuthOption {
                id: "oauth".to_owned(),
                name: "Sign in with Muse".to_owned(),
                description: Some("Starts Muse login on this computer.".to_owned()),
                kind: AuthMethodKind::OAuth,
            },
            api_opt("MUSE_API_KEY", "Muse"),
        ],
    }
}

/// Primary environment variable name for an agent's API key.
pub fn api_key_env_var(agent: Agent, value: &str) -> &'static str {
    let trimmed = value.trim();
    match agent {
        Agent::Claude => "ANTHROPIC_API_KEY",
        Agent::Codex => "OPENAI_API_KEY",
        Agent::Gemini => "GEMINI_API_KEY",
        Agent::Copilot => "GITHUB_TOKEN",
        Agent::Kimi => "KIMI_API_KEY",
        Agent::Muse => "MUSE_API_KEY",
        Agent::Opencode | Agent::Pi => {
            if trimmed.starts_with("sk-ant-") {
                "ANTHROPIC_API_KEY"
            } else if trimmed.starts_with("AIza") {
                "GEMINI_API_KEY"
            } else if trimmed.starts_with("sk-") {
                "OPENAI_API_KEY"
            } else {
                "ANTHROPIC_API_KEY"
            }
        }
        Agent::Antigravity => "GEMINI_API_KEY",
    }
}

fn env_dir_in(home: &Path) -> PathBuf {
    home.join(".herdr").join("agent-env")
}

fn env_file_in(home: &Path, agent: Agent) -> PathBuf {
    env_dir_in(home).join(format!("{}.env", agent.name()))
}

/// Loads saved API-key environment variables for `agent` from `~/.herdr/agent-env/`.
pub fn saved_env(agent: Agent) -> Vec<(String, String)> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    load_env_file(&env_file_in(&home, agent))
}

pub fn load_env_file(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            let k = k.trim();
            let v = v.trim();
            if k.is_empty() || v.is_empty() {
                return None;
            }
            Some((k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// Persists an API key for `agent` in `~/.herdr/agent-env/<agent>.env` (mode 0600).
pub fn save_api_key(agent: Agent, value: &str) -> Result<String> {
    let cleaned = value.trim();
    if cleaned.is_empty() || cleaned.len() > MAX_AUTH_CODE_BYTES || cleaned.contains(['\n', '\r']) {
        return Err(Error::InvalidApiKey);
    }
    let home = std::env::home_dir().ok_or(Error::HomeNotFound)?;
    let dir = env_dir_in(&home);
    let path = env_file_in(&home, agent);
    save_api_key_to(&dir, &path, agent, cleaned)
}

pub(crate) fn save_api_key_to(
    dir: &Path,
    path: &Path,
    agent: Agent,
    cleaned: &str,
) -> Result<String> {
    std::fs::create_dir_all(dir).map_err(Error::CreateEnvDir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let key_name = api_key_env_var(agent, cleaned);
    let mut existing = load_env_file(path);
    existing.retain(|(k, _)| k != key_name);
    existing.push((key_name.to_owned(), cleaned.to_owned()));
    let body = existing
        .iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect::<String>();
    std::fs::write(path, body).map_err(Error::WriteEnvFile)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(key_name.to_owned())
}

/// Passive, non-interactive check for whether `agent` appears to hold
/// credentials on this host (saved `~/.herdr/agent-env/<agent>.env`, process
/// env vars, or the agent's standard credential files).
pub fn is_authenticated(agent: Agent) -> bool {
    let home = std::env::home_dir();
    if is_authenticated_in(agent, home.as_deref(), |name| std::env::var(name).ok()) {
        return true;
    }
    #[cfg(target_os = "macos")]
    if agent == Agent::Claude && has_macos_claude_keychain_item() {
        return true;
    }
    false
}

/// Testable implementation of [`is_authenticated`] operating on an explicit
/// `home` directory and environment lookup function.
pub fn is_authenticated_in(
    agent: Agent,
    home: Option<&Path>,
    env_lookup: impl Fn(&str) -> Option<String>,
) -> bool {
    let has_env = |keys: &[&str]| {
        keys.iter()
            .any(|k| env_lookup(k).is_some_and(|v| !v.trim().is_empty()))
    };
    if let Some(home) = home
        && !load_env_file(&env_file_in(home, agent)).is_empty()
    {
        return true;
    }
    let non_empty_file = |path: PathBuf| {
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    };
    match agent {
        Agent::Claude => {
            if has_env(&["ANTHROPIC_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(home.join(".claude").join(".credentials.json"))
                || non_empty_file(home.join(".claude").join("credentials.json"))
                || std::fs::read_to_string(home.join(".claude.json"))
                    .map(|text| text.contains("\"oauthAccount\""))
                    .unwrap_or(false)
        }
        Agent::Codex => {
            if has_env(&["OPENAI_API_KEY"]) {
                return true;
            }
            let codex_home = env_lookup("CODEX_HOME")
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
                .or_else(|| home.map(|h| h.join(".codex")));
            codex_home.is_some_and(|dir| non_empty_file(dir.join("auth.json")))
        }
        Agent::Copilot => {
            if has_env(&["GITHUB_TOKEN", "GH_TOKEN", "COPILOT_GITHUB_TOKEN"]) {
                return true;
            }
            let Some(home) = home else { return false };
            let xdg_cfg = env_lookup("XDG_CONFIG_HOME")
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            non_empty_file(xdg_cfg.join("gh").join("hosts.yml"))
                || non_empty_file(xdg_cfg.join("github-copilot").join("hosts.json"))
                || non_empty_file(xdg_cfg.join("github-copilot").join("apps.json"))
                || non_empty_file(home.join(".copilot").join("config.json"))
        }
        Agent::Gemini => {
            if has_env(&["GEMINI_API_KEY", "GOOGLE_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(home.join(".gemini").join("oauth_creds.json"))
        }
        Agent::Kimi => {
            if has_env(&["KIMI_API_KEY", "MOONSHOT_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(home.join(".kimi").join("credentials.json"))
                || non_empty_file(home.join(".kimi").join("config.toml"))
        }
        Agent::Opencode => {
            if has_env(&["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            let xdg_data = env_lookup("XDG_DATA_HOME")
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local").join("share"));
            non_empty_file(xdg_data.join("opencode").join("auth.json"))
        }
        Agent::Pi => {
            if has_env(&["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(home.join(".pi").join("agent").join("auth.json"))
        }
        Agent::Antigravity => {
            if has_env(&["GEMINI_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(
                home.join(".gemini")
                    .join("antigravity")
                    .join("credentials.json"),
            ) || non_empty_file(home.join(".gemini").join("oauth_creds.json"))
        }
        Agent::Muse => {
            if has_env(&["MUSE_API_KEY"]) {
                return true;
            }
            let Some(home) = home else { return false };
            non_empty_file(home.join(".muse").join("credentials.json"))
        }
    }
}

#[cfg(target_os = "macos")]
fn has_macos_claude_keychain_item() -> bool {
    crate::new_command("/usr/bin/security")
        .args(["find-generic-password", "-s", "Claude Code-credentials"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Strips ANSI CSI/OSC escape sequences from terminal output lines.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' || (next == '\x1b' && chars.peek() == Some(&'\\')) {
                            if next == '\x1b' {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

/// Official OAuth/device-auth domain allowlist for each built-in coding agent.
/// Terminal output is untrusted; URLs outside these domains are never surfaced
/// as tappable sign-in links on mobile clients.
fn allowed_auth_domains(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &["claude.ai", "anthropic.com"],
        Agent::Codex => &["openai.com", "chatgpt.com"],
        Agent::Copilot => &["github.com"],
        Agent::Gemini | Agent::Antigravity => &["accounts.google.com", "google.com"],
        Agent::Kimi => &["kimi.com", "moonshot.cn", "moonshot.ai"],
        Agent::Muse => &["muse.ai"],
        Agent::Opencode | Agent::Pi => &[
            "opencode.ai",
            "claude.ai",
            "anthropic.com",
            "openai.com",
            "chatgpt.com",
            "github.com",
            "accounts.google.com",
        ],
    }
}

/// Returns true iff `candidate` is an HTTPS URL without userinfo or custom port
/// whose hostname is an exact or subdomain match of `agent`'s allowed auth domains.
pub fn is_allowed_auth_url(agent: Agent, candidate: &str) -> bool {
    let Some(rest) = candidate.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return false;
    }
    let host = match authority.split_once(':') {
        Some((h, "443")) => h,
        Some(_) => return false,
        None => authority,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    allowed_auth_domains(agent).iter().any(|allowed| {
        host == *allowed
            || (host.len() > allowed.len()
                && host.ends_with(allowed)
                && host.as_bytes()[host.len() - allowed.len() - 1] == b'.')
    })
}

/// Extracts the first `https://` URL on `line` whose host belongs to `agent`'s
/// official sign-in domain allowlist.
pub fn extract_url_for_agent(agent: Agent, line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(start) = rest.find("https://") {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')'))
            .unwrap_or(tail.len());
        let candidate = tail[..end].trim_end_matches(['.', ',', ';']);
        if is_allowed_auth_url(agent, candidate) {
            return Some(candidate.to_owned());
        }
        rest = &tail[end.max("https://".len())..];
    }
    None
}

/// Extracts a device authorization user code like `ABCD-1234` or `WDJB-MJHT`.
pub fn extract_device_code(line: &str) -> Option<String> {
    for raw in line.split_whitespace() {
        let token = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        if let Some((left, right)) = token.split_once('-')
            && !right.contains('-')
            && (4..=5).contains(&left.len())
            && (4..=5).contains(&right.len())
            && left
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && right
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && (left.chars().any(|c| c.is_ascii_uppercase())
                || right.chars().any(|c| c.is_ascii_uppercase()))
        {
            return Some(token.to_owned());
        }
    }
    None
}
