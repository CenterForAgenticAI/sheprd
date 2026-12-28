//! `sheprd-notify`: posts Sheprd's notifications about agents on this
//! computer while no Sheprd window runs. The app installs it as a user
//! service and removes it; `status` says what it is doing, for people or,
//! with `--json`, for scripts and the app.
//!
//! On Windows it has no console of its own, so its logon task opens no
//! window; whoever starts it with pipes still reads its output.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod catalog;
mod daemon;
mod log;
mod paths;
mod post;
mod saved;
mod service;

use paths::Paths;
use serde_json::json;
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

const USAGE: &str = "\
Usage: sheprd-notify COMMAND
  serve --app PATH               Post notifications while Sheprd is closed
  sync-service --app PATH        Install or remove the service as the settings ask
  install-service --app PATH     Run `serve` as a user service (idempotent)
  uninstall-service              Stop the service and remove it
  status [--json]                What the service is doing
  --version                      Print the version";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<&str> = match args.iter().map(|arg| arg.to_str()).collect() {
        Some(args) => args,
        None => return usage("arguments must be UTF-8"),
    };
    let paths = match Paths::current() {
        Ok(paths) => paths,
        Err(error) => return fail(&error),
    };
    match args.as_slice() {
        ["serve", "--app", app] => serve(&paths, PathBuf::from(app)),
        ["sync-service", "--app", app] => sync(&paths, PathBuf::from(app)),
        ["install-service", "--app", app] => install(&paths, PathBuf::from(app)),
        ["uninstall-service"] => match service::uninstall(&paths) {
            Ok(()) => {
                println!("Removed the {} service", service::LABEL);
                ExitCode::SUCCESS
            }
            Err(error) => fail(&error),
        },
        ["status"] => status(&paths, false),
        ["status", "--json"] => status(&paths, true),
        ["--version"] => {
            println!("sheprd-notify {}", version());
            ExitCode::SUCCESS
        }
        ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => usage("unknown command"),
    }
}

fn serve(paths: &Paths, app: PathBuf) -> ExitCode {
    log::init();
    match daemon::serve(paths, daemon::Options { app }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

/// Herdr's own config, whose shared delivery decided before Sheprd's own.
fn herdr_config() -> PathBuf {
    sheprd_client::local_path::herdr_config_path(sheprd_client::local_var)
}

fn version() -> &'static str {
    option_env!("HERDR_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// What the app runs whenever the notification settings may have changed:
/// the service runs while notices go to the OS and the user wants them
/// while Sheprd is closed, or while it keeps the app running, and is gone
/// otherwise.
fn sync(paths: &Paths, app: PathBuf) -> ExitCode {
    let wanted = match sheprd_notify::settings::Config::load(&paths.config, &herdr_config()) {
        Ok(config) => config.wants_service(),
        Err(error) => return fail(&error),
    };
    if wanted {
        return install(paths, app);
    }
    if !service::installed(paths) {
        println!("The service is off and not installed");
        return ExitCode::SUCCESS;
    }
    match service::uninstall(paths) {
        Ok(()) => {
            println!("Removed the {} service", service::LABEL);
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error),
    }
}

fn install(paths: &Paths, app: PathBuf) -> ExitCode {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return fail(&error),
    };
    let described = match service::describe(&exe, &app, paths) {
        Ok(described) => described,
        Err(error) => return fail(&error),
    };
    if service::current(&described, &exe, paths) {
        println!("The service is installed and running");
        return ExitCode::SUCCESS;
    }
    match service::install(&described, paths) {
        Ok(()) => {
            println!("Installed {}", described.file.display());
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error),
    }
}

fn status(paths: &Paths, as_json: bool) -> ExitCode {
    let config = sheprd_notify::settings::Config::load(&paths.config, &herdr_config());
    let settings = config
        .as_ref()
        .map(|config| config.notifications)
        .unwrap_or_default();
    let report = daemon::Report::read(&paths.report()).unwrap_or_default();
    let pid = daemon::lock::running(&paths.daemon_lock());
    let installed = service::installed(paths);
    let app = sheprd_notify::presence::app_posting(&paths.app_lock());
    let value = json!({
        "installed": installed,
        "running": pid.is_some(),
        "pid": pid,
        "delivery": settings.delivery().name(),
        "when_closed": settings.when_closed(),
        "wanted": config.as_ref().map_or(settings.background(), |config| config.wants_service()),
        "keep_running": config.as_ref().is_ok_and(|config| config.keep_running()),
        "app_posting": app,
        "connected": pid.is_some() && report.connected,
        "started_at": report.started_at,
        "posted_at": report.posted_at,
        "failed_at": report.failed_at,
        "error": report.error,
        "settings_error": config.err().map(|error| error.to_string()),
    });
    if as_json {
        println!("{value}");
        return ExitCode::SUCCESS;
    }
    let state = match (installed, pid, app) {
        (_, Some(_), true) => "running; Sheprd is open and posts its own notifications",
        (_, Some(_), false) => "running; posting while Sheprd is closed",
        (true, None, _) => "installed but not running",
        (false, None, _) => "not installed",
    };
    println!("sheprd-notify: {state}");
    println!(
        "delivery: {}; when closed: {}",
        settings.delivery().name(),
        if settings.when_closed() { "on" } else { "off" }
    );
    if let Some(error) = &report.error {
        println!("last error: {error}");
    }
    ExitCode::SUCCESS
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("sheprd-notify: {problem}\n{USAGE}");
    ExitCode::from(2)
}

fn fail(error: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("sheprd-notify: {error}");
    ExitCode::FAILURE
}
