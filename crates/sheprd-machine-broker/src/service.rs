//! Per-user background service management for `sheprd-machine-broker`
//! (LaunchAgent on macOS, systemd user unit on Linux).

use crate::{Error, Result};
#[cfg(target_os = "macos")]
use sheprd_machine_broker_client::{Client, paths};
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::{
    thread,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::{
    fs,
    process::{Command, Output, Stdio},
};

/// LaunchAgent label on macOS.
pub const MACOS_LABEL: &str = "so.pen.sheprd.machine-broker";
/// Systemd user unit name on Linux.
pub const LINUX_UNIT: &str = "sheprd-machine-broker.service";

/// How long an old service may take to end. launchd kills it after 20 seconds.
#[cfg(target_os = "macos")]
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(25);
/// How long a new one may take until it answers.
#[cfg(target_os = "macos")]
const BIND_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(any(target_os = "macos", test))]
const POLL: Duration = Duration::from_millis(50);

/// Configuration for the installed background broker service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceConfig {
    pub program: PathBuf,
    pub socket: Option<PathBuf>,
    pub mcp_http: Option<String>,
    pub tokens: Option<PathBuf>,
    pub log_path: PathBuf,
}

impl ServiceConfig {
    /// Builds the `ProgramArguments` / `ExecStart` argument list.
    pub fn arguments(&self) -> Vec<String> {
        let mut args = vec![
            self.program.to_string_lossy().into_owned(),
            "serve".to_owned(),
        ];
        if let Some(socket) = &self.socket {
            args.push("--socket".to_owned());
            args.push(socket.to_string_lossy().into_owned());
        }
        if let Some(mcp_http) = &self.mcp_http {
            args.push("--mcp-http".to_owned());
            args.push(mcp_http.clone());
        }
        if let Some(tokens) = &self.tokens {
            args.push("--tokens".to_owned());
            args.push(tokens.to_string_lossy().into_owned());
        }
        args
    }
}

/// Current installation and runtime state of the background broker service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceStatus {
    pub installed: bool,
    pub running: bool,
    pub pid: Option<u32>,
    pub definition_path: PathBuf,
}

/// Renders the macOS LaunchAgent `.plist` XML for `config`.
pub fn render_launchd_plist(label: &str, config: &ServiceConfig) -> String {
    let mut args_xml = String::new();
    for arg in config.arguments() {
        args_xml.push_str("    <string>");
        args_xml.push_str(&xml_escape(&arg));
        args_xml.push_str("</string>\n");
    }
    let label_xml = xml_escape(label);
    let log_xml = xml_escape(&config.log_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label_xml}</string>
  <key>ProgramArguments</key>
  <array>
{args_xml}  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>StandardErrorPath</key>
  <string>{log_xml}</string>
  <key>StandardOutPath</key>
  <string>{log_xml}</string>
</dict>
</plist>
"#
    )
}

/// Renders the Linux systemd user unit file for `config`.
pub fn render_systemd_unit(config: &ServiceConfig) -> String {
    let exec_start = config
        .arguments()
        .into_iter()
        .map(|arg| systemd_quote(&arg))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "[Unit]\n\
         Description=Sheprd Machine Broker\n\
         After=default.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exec_start}\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    )
}

/// Path where the current user's service definition is stored.
pub fn definition_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::InvalidRequest("HOME is not set".into()))?;
    Ok(definition_path_in_home(&home))
}

#[cfg(target_os = "macos")]
fn definition_path_in_home(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{MACOS_LABEL}.plist"))
}

#[cfg(not(target_os = "macos"))]
fn definition_path_in_home(home: &Path) -> PathBuf {
    home.join(".config")
        .join("systemd")
        .join("user")
        .join(LINUX_UNIT)
}

/// Whether the service is set up, without asking the system about it.
pub fn is_installed() -> bool {
    definition_path().is_ok_and(|path| path.is_file())
}

/// Restarts the installed service with its program as it is on disk now. Every
/// lease it granted ends.
pub fn restart() -> Result<()> {
    if !is_installed() {
        return Err(Error::NotFound("the background broker service".into()));
    }
    #[cfg(target_os = "macos")]
    let output = {
        let target = format!("{}/{MACOS_LABEL}", macos_domain());
        run_command("launchctl", &["kickstart", "-k", &target])?
    };
    #[cfg(target_os = "linux")]
    let output = run_command("systemctl", &["--user", "restart", LINUX_UNIT])?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Internal(format!(
            "could not restart the background broker: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    Err(Error::Unsupported(
        "user service management is supported on macOS and Linux".into(),
    ))
}

/// Installs and starts the per-user background broker service.
#[cfg(target_os = "macos")]
pub fn install(config: &ServiceConfig) -> Result<ServiceStatus> {
    let path = definition_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(log_parent) = config.log_path.parent()
        && !log_parent.as_os_str().is_empty()
    {
        fs::create_dir_all(log_parent)?;
    }
    // A menu bar takes this lock before it binds a broker of its own, which
    // would leave none to the service. Writing keeps the file it is on.
    let definition = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)?;
    definition.lock()?;
    let plist = render_launchd_plist(MACOS_LABEL, config);
    fs::write(&path, plist)?;

    let domain = macos_domain();
    let target = format!("{domain}/{MACOS_LABEL}");
    // Best-effort unload any existing definition before bootstrapping the new one.
    let _ = run_command("launchctl", &["bootout", &target]);
    // That returns while the old process may still be ending, and until it has,
    // launchd refuses the new definition.
    let is_loaded = || {
        run_command("launchctl", &["print", &target]).is_ok_and(|output| output.status.success())
    };
    if !wait_until(UNLOAD_TIMEOUT, || !is_loaded()) {
        return Err(Error::Internal(
            "the background broker that was running did not stop".into(),
        ));
    }
    let def_str = path.to_string_lossy().into_owned();
    let output = run_command("launchctl", &["bootstrap", &domain, &def_str])?;
    if !output.status.success() {
        return Err(Error::Internal(format!(
            "launchctl bootstrap failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let socket = config
        .socket
        .clone()
        .or_else(|| paths::default_socket_path().ok());
    if let Some(socket) = socket {
        wait_until(BIND_TIMEOUT, || Client::connect(&socket).is_ok());
    }
    drop(definition);
    status()
}

/// Checks `done` until it is so or `timeout` has passed. Returns whether it is.
#[cfg(any(target_os = "macos", test))]
fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(POLL);
    }
}

/// Stops and removes the per-user background broker service.
#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<()> {
    let path = definition_path()?;
    let target = format!("{}/{MACOS_LABEL}", macos_domain());
    let _ = run_command("launchctl", &["bootout", &target]);
    if path.exists() {
        fs::remove_file(&path)?;
    }
    Ok(())
}

/// Reports whether the macOS LaunchAgent is installed and running.
#[cfg(target_os = "macos")]
pub fn status() -> Result<ServiceStatus> {
    let path = definition_path()?;
    let installed = path.is_file();
    let target = format!("{}/{MACOS_LABEL}", macos_domain());
    let output = run_command("launchctl", &["print", &target])
        .ok()
        .filter(|out| out.status.success());
    let text = output
        .as_ref()
        .and_then(|out| std::str::from_utf8(&out.stdout).ok())
        .unwrap_or_default();
    let running = text.lines().any(|line| line == "\tstate = running");
    let pid = text
        .lines()
        .find_map(|line| line.strip_prefix("\tpid = ")?.parse().ok());
    Ok(ServiceStatus {
        installed,
        running,
        pid: pid.filter(|pid| *pid > 0),
        definition_path: path,
    })
}

/// Installs and starts the per-user systemd broker service on Linux.
#[cfg(target_os = "linux")]
pub fn install(config: &ServiceConfig) -> Result<ServiceStatus> {
    let path = definition_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, render_systemd_unit(config))?;
    let reload = run_command("systemctl", &["--user", "daemon-reload"])?;
    if !reload.status.success() {
        return Err(Error::Internal(format!(
            "systemctl daemon-reload failed: {}",
            String::from_utf8_lossy(&reload.stderr).trim()
        )));
    }
    let enable = run_command("systemctl", &["--user", "enable", "--now", LINUX_UNIT])?;
    if !enable.status.success() {
        return Err(Error::Internal(format!(
            "systemctl enable failed: {}",
            String::from_utf8_lossy(&enable.stderr).trim()
        )));
    }
    status()
}

/// Stops and removes the per-user systemd broker service on Linux.
#[cfg(target_os = "linux")]
pub fn uninstall() -> Result<()> {
    let path = definition_path()?;
    let _ = run_command("systemctl", &["--user", "disable", "--now", LINUX_UNIT]);
    if path.exists() {
        fs::remove_file(&path)?;
    }
    let _ = run_command("systemctl", &["--user", "daemon-reload"]);
    Ok(())
}

/// Reports whether the systemd user service is installed and active on Linux.
#[cfg(target_os = "linux")]
pub fn status() -> Result<ServiceStatus> {
    let path = definition_path()?;
    let installed = path.is_file();
    let output = run_command(
        "systemctl",
        &[
            "--user",
            "show",
            LINUX_UNIT,
            "--property=ActiveState,MainPID",
        ],
    )
    .ok()
    .filter(|out| out.status.success());
    let text = output
        .as_ref()
        .and_then(|out| std::str::from_utf8(&out.stdout).ok())
        .unwrap_or_default();
    let running = text.lines().any(|line| line == "ActiveState=active");
    let pid = text
        .lines()
        .find_map(|line| line.strip_prefix("MainPID=")?.parse().ok());
    Ok(ServiceStatus {
        installed,
        running,
        pid: pid.filter(|pid| *pid > 0),
        definition_path: path,
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn install(_config: &ServiceConfig) -> Result<ServiceStatus> {
    Err(Error::Unsupported(
        "user service management is supported on macOS and Linux".into(),
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn uninstall() -> Result<()> {
    Err(Error::Unsupported(
        "user service management is supported on macOS and Linux".into(),
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn status() -> Result<ServiceStatus> {
    Err(Error::Unsupported(
        "user service management is supported on macOS and Linux".into(),
    ))
}

#[cfg(target_os = "macos")]
fn macos_domain() -> String {
    let uid = nix_or_id_uid();
    format!("gui/{uid}")
}

#[cfg(target_os = "macos")]
fn nix_or_id_uid() -> String {
    if let Ok(output) = run_command("id", &["-u"])
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !text.is_empty() {
            return text;
        }
    }
    "501".to_owned()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(clippy::disallowed_methods)]
fn run_command(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(Error::Io)
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn systemd_quote(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        match ch {
            '\\' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
