//! The daemon as a user service, started at login and again after a crash:
//! a launchd agent on macOS, a systemd user unit on Linux, a logon task on
//! Windows. No admin rights and nothing outside the user's home. The app
//! installs it while notifications go to the OS and Sheprd should post them
//! when closed, and removes it otherwise. Installing what is already
//! installed, with the same program running, changes nothing.

use crate::{daemon::Report, paths::Paths};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

/// The launchd label, under the app's bundle identifier.
pub const LABEL: &str = "so.pen.herdr-gpui.notify";
/// The app's bundle identifier, which macOS lists the agent under.
const BUNDLE: &str = "so.pen.herdr-gpui";
pub const UNIT: &str = "sheprd-notify.service";
pub const TASK: &str = "Sheprd Notifications";
/// What the daemon's environment keeps from the app's: where the app keeps
/// its files and finds herdr-core.
const PASSED: &[&str] = &[
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "HC_SOCKET",
    "HC_SESSION",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{command} failed: {stderr}")]
    Command { command: String, stderr: String },
    #[error("no home directory")]
    NoHome,
    #[error("USERNAME is not set, so the task cannot name its user")]
    NoUser,
}

/// A service definition: the file it is written to, and the commands that
/// load it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub file: PathBuf,
    pub content: String,
    pub commands: Vec<Vec<String>>,
}

fn home() -> Result<PathBuf, Error> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or(Error::NoHome)
}

/// Where the definition goes. Windows keeps the task's definition in the
/// daemon's folder.
fn file(paths: &Paths) -> Result<PathBuf, Error> {
    if cfg!(target_os = "macos") {
        Ok(home()?
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    } else if cfg!(windows) {
        Ok(paths.own().join("task.xml"))
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map_or_else(|| home().map(|home| home.join(".config")), Ok)?;
        Ok(config.join("systemd/user").join(UNIT))
    }
}

/// Whether the service is installed.
pub fn installed(paths: &Paths) -> bool {
    file(paths).is_ok_and(|file| file.is_file())
}

fn environment() -> Vec<(&'static str, String)> {
    let mut passed = vec![("PATH", std::env::var("PATH").unwrap_or_default())];
    for name in PASSED {
        if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            passed.push((name, value.to_string_lossy().into_owned()));
        }
    }
    passed
}

/// The service that runs `exe serve --app APP`.
pub fn describe(exe: &Path, app: &Path, paths: &Paths) -> Result<Service, Error> {
    describe_with(exe, app, paths, &environment())
}

fn describe_with(
    exe: &Path,
    app: &Path,
    paths: &Paths,
    environment: &[(&str, String)],
) -> Result<Service, Error> {
    let file = file(paths)?;
    let exe = exe.to_string_lossy();
    let app = app.to_string_lossy();
    if cfg!(target_os = "macos") {
        let log = xml(&paths.log().to_string_lossy());
        let variables: String = environment
            .iter()
            .map(|(name, value)| format!("<key>{name}</key><string>{}</string>", xml(value)))
            .collect();
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>AssociatedBundleIdentifiers</key><string>{BUNDLE}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>serve</string><string>--app</string><string>{}</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ProcessType</key><string>Background</string>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
  <key>EnvironmentVariables</key><dict>{variables}</dict>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#,
            xml(&exe),
            xml(&app),
        );
        let target = format!("gui/{}", user_id());
        return Ok(Service {
            commands: vec![
                vec![
                    "launchctl".into(),
                    "bootout".into(),
                    format!("{target}/{LABEL}"),
                ],
                vec![
                    "launchctl".into(),
                    "bootstrap".into(),
                    target,
                    file.to_string_lossy().into_owned(),
                ],
            ],
            file,
            content,
        });
    }
    if cfg!(windows) {
        let task = |args: &[&str]| -> Vec<String> {
            std::iter::once("schtasks")
                .chain(args.iter().copied())
                .map(str::to_owned)
                .collect()
        };
        let definition = file.to_string_lossy().into_owned();
        return Ok(Service {
            commands: vec![
                task(&["/End", "/TN", TASK]),
                task(&["/Create", "/TN", TASK, "/XML", &definition, "/F"]),
                task(&["/Run", "/TN", TASK]),
            ],
            content: scheduled_task(&exe, &app, &windows_user()?),
            file,
        });
    }
    let variables: String = environment
        .iter()
        .map(|(name, value)| format!("Environment=\"{name}={}\"\n", systemd_quote(value)))
        .collect();
    let content = format!(
        "[Unit]\nDescription=Sheprd notifications while Sheprd is closed\n\n[Service]\n\
         ExecStart=\"{}\" serve --app \"{}\"\nRestart=on-failure\nRestartSec=10\n{variables}\n\
         [Install]\nWantedBy=default.target\n",
        // `$` would name a variable in a command line, though not in
        // `Environment=`.
        systemd_quote(&exe).replace('$', "$$"),
        systemd_quote(&app).replace('$', "$$"),
    );
    let systemctl = |args: &[&str]| -> Vec<String> {
        ["systemctl", "--user"]
            .into_iter()
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect()
    };
    Ok(Service {
        commands: vec![
            systemctl(&["daemon-reload"]),
            systemctl(&["enable", UNIT]),
            systemctl(&["restart", UNIT]),
        ],
        file,
        content,
    })
}

/// Whether the service as `service` describes it is in place and runs the
/// program at `exe` as it is now, so installing again would change nothing.
pub fn current(service: &Service, exe: &Path, paths: &Paths) -> bool {
    let expected = if cfg!(windows) {
        sheprd_client::task_scheduler::utf16(&service.content)
    } else {
        service.content.clone().into_bytes()
    };
    let written = fs::read(&service.file).is_ok_and(|bytes| bytes == expected);
    let running = crate::daemon::lock::running(&paths.daemon_lock()).is_some();
    let same_program = Report::read(&paths.report())
        .and_then(|report| report.program)
        .is_some_and(|program| Some(program) == crate::daemon::program_stamp(exe));
    written && running && same_program
}

/// Writes `service` and loads it, replacing a running daemon.
pub fn install(service: &Service, paths: &Paths) -> Result<(), Error> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Io { path, source }
    };
    fs::create_dir_all(paths.own()).map_err(io(&paths.own()))?;
    if let Some(parent) = service.file.parent() {
        fs::create_dir_all(parent).map_err(io(parent))?;
    }
    let bytes = if cfg!(windows) {
        sheprd_client::task_scheduler::utf16(&service.content)
    } else {
        service.content.clone().into_bytes()
    };
    fs::write(&service.file, bytes).map_err(io(&service.file))?;
    for (index, command) in service.commands.iter().enumerate() {
        // Stopping what is not loaded or running fails; that is fine.
        let stops = index == 0 && !cfg!(target_os = "linux");
        match run(command) {
            Err(_) if stops => {}
            other => other?,
        }
    }
    Ok(())
}

/// Removes the service from inside the daemon it runs, which then exits:
/// the definition goes first and nothing is stopped, since stopping the
/// service would end this process before the definition was gone. An exit
/// that succeeded is not restarted.
pub fn remove_from_inside(paths: &Paths) -> Result<(), Error> {
    let file = file(paths)?;
    let commands: Vec<Vec<String>> = if cfg!(target_os = "macos") {
        Vec::new()
    } else if cfg!(windows) {
        vec![vec![
            "schtasks".into(),
            "/Delete".into(),
            "/TN".into(),
            TASK.into(),
            "/F".into(),
        ]]
    } else {
        vec![vec![
            "systemctl".into(),
            "--user".into(),
            "disable".into(),
            UNIT.into(),
        ]]
    };
    for command in &commands {
        let _ = run(command);
    }
    match fs::remove_file(&file) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(Error::Io { path: file, source }),
    }
    if cfg!(target_os = "linux") {
        let _ = run(&["systemctl".into(), "--user".into(), "daemon-reload".into()]);
    }
    Ok(())
}

/// Stops the daemon and removes the service. Nothing installed is fine.
pub fn uninstall(paths: &Paths) -> Result<(), Error> {
    let commands: Vec<Vec<String>> = if cfg!(target_os = "macos") {
        vec![vec![
            "launchctl".into(),
            "bootout".into(),
            format!("gui/{}/{LABEL}", user_id()),
        ]]
    } else if cfg!(windows) {
        vec![
            vec!["schtasks".into(), "/End".into(), "/TN".into(), TASK.into()],
            vec![
                "schtasks".into(),
                "/Delete".into(),
                "/TN".into(),
                TASK.into(),
                "/F".into(),
            ],
        ]
    } else {
        vec![vec![
            "systemctl".into(),
            "--user".into(),
            "disable".into(),
            "--now".into(),
            UNIT.into(),
        ]]
    };
    for command in &commands {
        let _ = run(command);
    }
    let file = file(paths)?;
    match fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::Io { path: file, source }),
    }
}

fn run(command: &[String]) -> Result<(), Error> {
    let Some((program, args)) = command.split_first() else {
        return Ok(());
    };
    let output = sheprd_client::new_command(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Io {
            path: PathBuf::from(program),
            source,
        })?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::Command {
        command: command.join(" "),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// `DOMAIN\\name`, whose sign-in starts the Windows task.
fn windows_user() -> Result<String, Error> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let name = var("USERNAME").ok_or(Error::NoUser)?;
    Ok(match var("USERDOMAIN") {
        Some(domain) => format!("{domain}\\{name}"),
        None => name,
    })
}

/// A Task Scheduler task that starts the daemon when `user` signs in.
/// Written as XML rather than through `schtasks /TR`, as the remote control
/// service's is, because only XML lifts the default three-day run limit and
/// the battery rules that would stop it. The task passes no environment:
/// Windows keeps the app's folders in the user's own.
fn scheduled_task(exe: &str, app: &str, user: &str) -> String {
    use sheprd_client::task_scheduler::windows_word;
    let arguments = xml(&["serve", "--app", app]
        .iter()
        .map(|word| windows_word(word))
        .collect::<Vec<_>>()
        .join(" "));
    let (command, user) = (xml(exe), xml(user));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
         \x20 <RegistrationInfo>\r\n\
         \x20   <Description>Sheprd notifications while Sheprd is closed</Description>\r\n\
         \x20 </RegistrationInfo>\r\n\
         \x20 <Triggers>\r\n\
         \x20   <LogonTrigger>\r\n\
         \x20     <Enabled>true</Enabled>\r\n\
         \x20     <UserId>{user}</UserId>\r\n\
         \x20   </LogonTrigger>\r\n\
         \x20 </Triggers>\r\n\
         \x20 <Principals>\r\n\
         \x20   <Principal id=\"Author\">\r\n\
         \x20     <UserId>{user}</UserId>\r\n\
         \x20     <LogonType>InteractiveToken</LogonType>\r\n\
         \x20     <RunLevel>LeastPrivilege</RunLevel>\r\n\
         \x20   </Principal>\r\n\
         \x20 </Principals>\r\n\
         \x20 <Settings>\r\n\
         \x20   <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
         \x20   <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
         \x20   <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
         \x20   <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\r\n\
         \x20   <RestartOnFailure>\r\n\
         \x20     <Interval>PT1M</Interval>\r\n\
         \x20     <Count>3</Count>\r\n\
         \x20   </RestartOnFailure>\r\n\
         \x20 </Settings>\r\n\
         \x20 <Actions Context=\"Author\">\r\n\
         \x20   <Exec>\r\n\
         \x20     <Command>{command}</Command>\r\n\
         \x20     <Arguments>{arguments}</Arguments>\r\n\
         \x20   </Exec>\r\n\
         \x20 </Actions>\r\n\
         </Task>\r\n"
    )
}

/// Text inside a systemd double-quoted word: backslashes and quotes are
/// escaped, and `%` starts a specifier, so it is doubled.
fn systemd_quote(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(unix)]
fn user_id() -> u32 {
    rustix::process::getuid().as_raw()
}

#[cfg(not(unix))]
fn user_id() -> u32 {
    0
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
