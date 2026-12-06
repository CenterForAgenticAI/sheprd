//! Headless authentication helpers for ACP agents so phones and remote desktops
//! can sign into any agent running on a server without a local browser.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use sheprd_chat_protocol::{Agent, AuthMethodKind, AuthOption, AuthPrompt, AuthState};

const MAX_KEY_LEN: usize = 512;
const OUTPUT_LINE_LIMIT: usize = 400;

/// Events emitted by an active headless login subprocess.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AuthEvent {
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
pub(crate) struct AuthRunner {
    pub(crate) agent: Agent,
    pub(crate) method_id: String,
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
    pub(crate) fn api_key(agent: Agent) -> Self {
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
    pub(crate) fn spawn_cli(
        agent: Agent,
        method_id: &str,
        cwd: &Path,
        search_path: Option<&std::ffi::OsStr>,
    ) -> Result<Self, String> {
        let spec = login_command(agent, method_id).ok_or_else(|| {
            format!(
                "No headless sign-in command available for {}",
                agent.display_name()
            )
        })?;
        let program_path = crate::agents::find_program(spec.program, search_path)
            .map(|p| p.into_os_string())
            .unwrap_or_else(|| spec.program.into());
        let (tx, rx) = unbounded();

        let mut cmd = build_login_command(&program_path, spec.args);
        cmd.current_dir(cwd)
            .env("NO_BROWSER", "true")
            .env("BROWSER", "echo")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(path) = search_path {
            cmd.env("PATH", path);
        }
        let mut child = cmd
            .spawn()
            .map_err(|error| format!("Could not start `{}`: {error}", spec.program))?;
        let stdin = child.stdin.take().map(|s| Arc::new(Mutex::new(s)));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(child));

        let shared_state = Arc::new(Mutex::new(ExtractedAuth::new(spec.expects_code)));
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

    pub(crate) fn drain(&self) -> Vec<AuthEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            out.push(event);
        }
        out
    }

    pub(crate) fn send_input(&self, line: &str) -> Result<(), String> {
        let Some(stdin) = &self.stdin else {
            return Err("Sign-in process does not accept text input.".to_owned());
        };
        let mut guard = stdin.lock().unwrap_or_else(PoisonError::into_inner);
        writeln!(guard, "{line}").map_err(|e| format!("Could not send code: {e}"))?;
        let _ = guard.flush();
        Ok(())
    }

    pub(crate) fn stop(&mut self) {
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

/// Builds a command wrapped in `script` on Linux when available so CLIs that
/// check `isatty` still print their interactive OAuth/device URLs.
fn build_login_command(program: &std::ffi::OsStr, args: &[&str]) -> std::process::Command {
    #[cfg(target_os = "linux")]
    if Path::new("/usr/bin/script").exists() {
        let mut quoted = shell_quote(&program.to_string_lossy());
        for arg in args {
            quoted.push(' ');
            quoted.push_str(&shell_quote(arg));
        }
        let mut cmd = sheprd_client::new_command("/usr/bin/script");
        cmd.args(["-qefc", &quoted, "/dev/null"]);
        return cmd;
    }
    let mut cmd = sheprd_client::new_command(program);
    cmd.args(args);
    cmd
}

#[cfg(target_os = "linux")]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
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
                            "Open the sign-in link and enter code {code}. The chat will resume automatically."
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

/// Builds the initial [`AuthPrompt`] for an agent that returned `auth_required`.
pub(crate) fn prompt_for(agent: Agent, message: String) -> AuthPrompt {
    AuthPrompt {
        agent: agent.name().to_owned(),
        agent_name: agent.display_name().to_owned(),
        methods: methods_for(agent),
        state: AuthState::Required { message },
    }
}

/// Returns the supported headless sign-in methods for `agent`.
pub(crate) fn methods_for(agent: Agent) -> Vec<AuthOption> {
    let api_opt = |env_name: &str, provider: &str| AuthOption {
        id: "api_key".to_owned(),
        name: format!("Use {provider} API Key"),
        description: Some(format!("Saves {env_name} securely on this server.")),
        kind: AuthMethodKind::ApiKey,
    };
    match agent {
        Agent::Claude => vec![
            AuthOption {
                id: "oauth".to_owned(),
                name: "Sign in with Claude".to_owned(),
                description: Some("Opens Claude sign-in on your phone or browser.".to_owned()),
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
                description: Some("Starts opencode auth login on the server.".to_owned()),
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
                description: Some("Starts Muse login on the server.".to_owned()),
                kind: AuthMethodKind::OAuth,
            },
            api_opt("MUSE_API_KEY", "Muse"),
        ],
    }
}

/// Primary environment variable name for an agent's API key.
pub(crate) fn api_key_env_var(agent: Agent, value: &str) -> &'static str {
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

fn env_dir() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".herdr").join("agent-env"))
}

fn env_file(agent: Agent) -> Option<PathBuf> {
    env_dir().map(|dir| dir.join(format!("{}.env", agent.name())))
}

/// Loads saved API-key environment variables for `agent` from `~/.herdr/agent-env/`.
pub(crate) fn saved_env(agent: Agent) -> Vec<(String, String)> {
    let Some(path) = env_file(agent) else {
        return Vec::new();
    };
    load_env_file(&path)
}

pub(crate) fn load_env_file(path: &Path) -> Vec<(String, String)> {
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
pub(crate) fn save_api_key(agent: Agent, value: &str) -> Result<String, String> {
    let cleaned = value.trim();
    if cleaned.is_empty() || cleaned.len() > MAX_KEY_LEN || cleaned.contains(['\n', '\r']) {
        return Err("Invalid API key format.".to_owned());
    }
    let dir = env_dir().ok_or_else(|| "Could not locate home directory.".to_owned())?;
    let path = dir.join(format!("{}.env", agent.name()));
    save_api_key_to(&dir, &path, agent, cleaned)
}

fn save_api_key_to(dir: &Path, path: &Path, agent: Agent, cleaned: &str) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create agent-env dir: {e}"))?;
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
    std::fs::write(path, body).map_err(|e| format!("Could not write agent credential: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(key_name.to_owned())
}

/// Strips ANSI CSI/OSC escape sequences from terminal output lines.
pub(crate) fn strip_ansi(input: &str) -> String {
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
        Agent::Opencode => &[
            "opencode.ai",
            "claude.ai",
            "anthropic.com",
            "openai.com",
            "chatgpt.com",
            "github.com",
            "accounts.google.com",
        ],
        Agent::Pi => &[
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
pub(crate) fn is_allowed_auth_url(agent: Agent, candidate: &str) -> bool {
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
pub(crate) fn extract_url_for_agent(agent: Agent, line: &str) -> Option<String> {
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
pub(crate) fn extract_device_code(line: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_urls_and_device_codes_through_ansi() {
        let raw = "\x1b[1mOpen https://auth.openai.com/codex/device and enter code \x1b[32mWDJB-MJHT\x1b[0m.\n";
        let clean = strip_ansi(raw);
        assert_eq!(
            extract_url_for_agent(Agent::Codex, &clean).as_deref(),
            Some("https://auth.openai.com/codex/device")
        );
        assert_eq!(extract_device_code(&clean).as_deref(), Some("WDJB-MJHT"));
    }

    #[test]
    fn rejects_untrusted_or_lookalike_sign_in_urls() {
        assert_eq!(
            extract_url_for_agent(Agent::Claude, "Sign in at https://attacker.example/login"),
            None
        );
        assert_eq!(
            extract_url_for_agent(Agent::Codex, "https://openai.com.evil.example/codex/device"),
            None
        );
        assert_eq!(
            extract_url_for_agent(Agent::Codex, "https://auth.openai.com@evil.example/login"),
            None
        );
        assert_eq!(
            extract_url_for_agent(Agent::Copilot, "https://claude.ai/login"),
            None
        );
        assert_eq!(
            extract_url_for_agent(
                Agent::Copilot,
                "Visit https://github.com/login/device to continue"
            )
            .as_deref(),
            Some("https://github.com/login/device")
        );
        assert_eq!(
            extract_url_for_agent(
                Agent::Claude,
                "Open https://claude.ai/oauth/authorize?client_id=123"
            )
            .as_deref(),
            Some("https://claude.ai/oauth/authorize?client_id=123")
        );
    }

    #[test]
    fn saves_and_reloads_api_key_privately() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("claude.env");
        let var = save_api_key_to(tmp.path(), &path, Agent::Claude, "sk-ant-test-123")?;
        assert_eq!(var, "ANTHROPIC_API_KEY");
        let loaded = load_env_file(&path);
        assert_eq!(
            loaded,
            vec![("ANTHROPIC_API_KEY".to_owned(), "sk-ant-test-123".to_owned())]
        );
        Ok(())
    }

    #[test]
    fn every_builtin_agent_has_at_least_one_auth_method() {
        for agent in Agent::ALL {
            assert!(
                !methods_for(*agent).is_empty(),
                "agent {} missing auth methods",
                agent.name()
            );
        }
    }
}
