//! `sheprd-machine-broker log`: read what agents say they ran, write to it from
//! a script, and connect agents, here or on another computer.

use crate::{Options, mcp_context, next_value, parse_options, resolve_socket};
use sheprd_machine_broker::agent_log::prompt::{Server, setup};
use sheprd_machine_broker_client::{
    Client, Error, paths,
    protocol::{
        AgentLog, LogComputer, LogEntry, LogLevel, LogLink, LogNote, LogQuery, LogResult, Owner,
        OwnerKind,
    },
};

pub(crate) const USAGE: &str = "\
  sheprd-machine-broker log [list] [--level info|change|destructive] [--limit N] [--before ID] [--json]\n\
  sheprd-machine-broker log write --level LEVEL --message TEXT [--command TEXT --host NAME] [--folder PATH] [--task TEXT] [--owner-label NAME] [--project NAME [--worktree NAME]] [--json]\n\
  sheprd-machine-broker log finish ID (--ok | --failed) [--exit-code N] [--message TEXT] [--json]\n\
  sheprd-machine-broker log prompt [--computer SSH_HOST]\n\
    Prints what to paste into an agent so that it logs what it runs. With --computer, for an agent on\n\
    that computer: the broker keeps an SSH connection to it open, and the prompt holds a key that only writes to the log.\n\
  sheprd-machine-broker log computers [--json]\n\
  sheprd-machine-broker log computers remove SSH_HOST";

/// Every run is another process, so entries share one owner, or `finish`
/// could not find what `write` wrote.
const OWNER: &str = "agent-log-cli";

/// The options only these commands have.
#[derive(Default)]
struct LogOptions {
    before: Option<i64>,
    command: Option<String>,
    computer: Option<String>,
    exit_code: Option<i32>,
    folder: Option<String>,
    host: Option<String>,
    level: Option<LogLevel>,
    message: Option<String>,
    ok: Option<bool>,
    task: Option<String>,
}

/// Takes them out of `args`, and leaves the rest to the common options.
fn parse(args: &[String]) -> Result<(LogOptions, Options), String> {
    let mut log = LogOptions::default();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let text = |i: &mut usize| next_value(args, i, &args[*i].clone()).map(str::to_owned);
        match args[i].as_str() {
            // keep-sorted start block=yes
            "--before" => {
                let raw = text(&mut i)?;
                log.before = Some(
                    raw.parse()
                        .map_err(|_| format!("invalid --before value: {raw}"))?,
                );
            }
            "--command" => log.command = Some(text(&mut i)?),
            "--computer" => log.computer = Some(text(&mut i)?),
            "--exit-code" => {
                let raw = text(&mut i)?;
                log.exit_code = Some(
                    raw.parse()
                        .map_err(|_| format!("invalid --exit-code value: {raw}"))?,
                );
            }
            "--failed" => log.ok = Some(false),
            "--folder" => log.folder = Some(text(&mut i)?),
            "--host" => log.host = Some(text(&mut i)?),
            "--level" => log.level = Some(level(&text(&mut i)?)?),
            "--message" => log.message = Some(text(&mut i)?),
            "--ok" => log.ok = Some(true),
            "--task" => log.task = Some(text(&mut i)?),
            // keep-sorted end
            flag => {
                rest.push(flag.to_owned());
                // A common option's value may look like one of ours.
                if flag.starts_with("--") && flag != "--json" {
                    rest.push(text(&mut i)?);
                }
            }
        }
        i += 1;
    }
    Ok((log, parse_options(&rest)?))
}

fn level(name: &str) -> Result<LogLevel, String> {
    match name {
        "info" => Ok(LogLevel::Info),
        "change" => Ok(LogLevel::Change),
        "destructive" => Ok(LogLevel::Destructive),
        other => Err(format!(
            "invalid level '{other}'; expected info, change, or destructive"
        )),
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (action, rest) = match args.split_first() {
        Some((first, rest)) if !first.starts_with('-') => (first.as_str(), rest),
        _ => ("list", args),
    };
    let (log, common) = parse(rest)?;
    match action {
        "list" => list(&log, &common),
        "write" => write(log, common),
        "finish" => finish(log, &common),
        "prompt" => prompt(&log, &common),
        "computers" => computers(&common),
        other => Err(format!(
            "unknown log subcommand: {other}; expected list, write, finish, prompt, or computers"
        )),
    }
}

fn connect(common: &Options) -> Result<Client, String> {
    Client::connect(resolve_socket(common)?).map_err(|error| error.to_string())
}

fn person() -> Result<Owner, String> {
    Owner::new("broker-cli-human", "Human CLI", OwnerKind::Human).map_err(|error| error.to_string())
}

fn agent(label: Option<&str>) -> Result<Owner, String> {
    Owner::new(OWNER, label.unwrap_or("Script"), OwnerKind::Agent)
        .map_err(|error| error.to_string())
}

fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn list(log: &LogOptions, common: &Options) -> Result<(), String> {
    let found = connect(common)?
        .log_read(LogQuery {
            since_ms: None,
            level: log.level,
            before_id: log.before,
            limit: common.limit,
        })
        .map_err(|error| error.to_string())?;
    if common.json {
        return print_json(&found);
    }
    if let Some(problem) = &found.problem {
        return Err(format!("the agent log is off: {problem}"));
    }
    if found.entries.is_empty() {
        println!("No agent has logged anything. `log prompt` prints how to ask one to.");
    }
    // Oldest first, as a terminal scrolls.
    for entry in found.entries.iter().rev() {
        println!("{}", line(entry));
    }
    if let Some(oldest) = found.entries.last().filter(|_| found.truncated) {
        eprintln!(
            "There are older entries. Add --before {} to read them.",
            oldest.id
        );
    }
    Ok(())
}

/// One entry on one line. Agents wrote the text, so nothing in it may move
/// the cursor or start a line of its own.
fn line(entry: &LogEntry) -> String {
    let level = match entry.note.level {
        LogLevel::Info => "info",
        LogLevel::Change => "change",
        LogLevel::Destructive => "DESTRUCTIVE",
    };
    let result = match (&entry.result, &entry.note.command) {
        (Some(result), _) => {
            let mut text = if result.ok { "done" } else { "failed" }.to_owned();
            if let Some(code) = result.exit_code {
                text.push_str(&format!(" (exit {code})"));
            }
            if let Some(message) = &result.message {
                text.push_str(&format!(": {message}"));
            }
            text
        }
        (None, Some(_)) => "no result reported".to_owned(),
        (None, None) => String::new(),
    };
    let what = entry.note.command.as_ref().map_or_else(
        || entry.note.message.clone(),
        |command| format!("{command}  # {}", entry.note.message),
    );
    let mut parts = vec![
        format!("#{}", entry.id),
        level.to_owned(),
        entry.owner.display_name(),
        entry.note.host.clone().unwrap_or_else(|| "-".to_owned()),
        what,
    ];
    if !result.is_empty() {
        parts.push(result);
    }
    parts
        .join("  ")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn write(log: LogOptions, common: Options) -> Result<(), String> {
    let mut client = connect(&common)?;
    let owner = agent(common.owner_label.as_deref())?
        .with_context(mcp_context(common.project, common.worktree)?);
    let note = LogNote {
        level: log.level.ok_or("log write requires --level LEVEL")?,
        message: log.message.ok_or("log write requires --message TEXT")?,
        command: log.command,
        host: log.host,
        folder: log.folder,
        task: log.task,
    };
    let entry = client
        .log_write(owner, note)
        .map_err(|error| error.to_string())?;
    if common.json {
        return print_json(&entry);
    }
    println!("{}", entry.id);
    Ok(())
}

fn finish(log: LogOptions, common: &Options) -> Result<(), String> {
    let id = match common.positional.as_slice() {
        [id] => id
            .parse::<i64>()
            .map_err(|_| format!("invalid log entry ID: {id}"))?,
        _ => return Err("log finish requires the ID log write printed".into()),
    };
    let result = LogResult {
        ok: log.ok.ok_or("log finish requires --ok or --failed")?,
        exit_code: log.exit_code,
        message: log.message,
    };
    let entry = connect(common)?
        .log_finish(agent(None)?, id, result)
        .map_err(|error| error.to_string())?;
    if common.json {
        return print_json(&entry);
    }
    println!("Logged the result of {}", entry.id);
    Ok(())
}

fn prompt(log: &LogOptions, common: &Options) -> Result<(), String> {
    if let Some(host) = &log.computer {
        let (computer, key) = connect(common)?
            .log_connect(person()?, host.clone())
            .map_err(|error| error.to_string())?;
        print!(
            "{}",
            setup(&Server::On {
                computer: &computer,
                key: &key,
            })
        );
        eprintln!("Agents on {host} can log once `log computers` shows it connected.");
        return Ok(());
    }
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let socket = resolve_socket(common)?;
    // One that is not running may be a newer one once it is.
    if let Ok(mut client) = Client::connect(&socket) {
        let query = LogQuery {
            limit: Some(1),
            ..LogQuery::default()
        };
        if let Some(problem) = log_problem(client.log_read(query)) {
            return Err(format!("agents cannot log yet: {problem}"));
        }
    }
    let usual = paths::default_socket_path().is_ok_and(|path| path == socket);
    print!(
        "{}",
        setup(&Server::Here {
            program: &program.to_string_lossy(),
            socket: (!usual).then_some(socket.to_string_lossy()).as_deref(),
        })
    );
    Ok(())
}

/// What keeps agents from logging, if `read` tells.
fn log_problem(read: Result<AgentLog, Error>) -> Option<String> {
    match read {
        Ok(log) => log.problem,
        Err(error) => error.is_unknown_request().then(|| error.to_string()),
    }
}

fn computers(common: &Options) -> Result<(), String> {
    let mut client = connect(common)?;
    let found = match common.positional.as_slice() {
        [] => client.log_computers(),
        [action, host] if action == "remove" => client.log_disconnect(person()?, host.clone()),
        _ => return Err("expected `log computers` or `log computers remove SSH_HOST`".into()),
    }
    .map_err(|error| error.to_string())?;
    if common.json {
        return print_json(&found);
    }
    if found.is_empty() {
        println!("No other computers. `log prompt --computer SSH_HOST` adds one.");
    }
    for LogComputer { host, port, link } in found {
        let state = match link {
            LogLink::Connecting => "connecting".to_owned(),
            LogLink::Connected => "connected".to_owned(),
            LogLink::Failed { reason } => format!("failed: {reason}"),
        };
        println!("{host}  port {port}  {state}");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn args(text: &[&str]) -> Vec<String> {
        text.iter().map(|&text| text.to_owned()).collect()
    }

    #[test]
    fn options_mix_with_the_common_ones() {
        let (log, common) = parse(&args(&[
            "7",
            "--failed",
            "--exit-code",
            "-1",
            "--message",
            "--json",
            "--json",
            "--socket",
            "--ok",
        ]))
        .unwrap();
        assert_eq!((log.ok, log.exit_code), (Some(false), Some(-1)));
        assert_eq!(log.message.as_deref(), Some("--json"));
        assert!(common.json);
        assert_eq!(common.positional, ["7"]);
        assert_eq!(common.socket.unwrap(), std::path::Path::new("--ok"));
        assert!(parse(&args(&["--level", "huge"])).is_err());
        assert!(parse(&args(&["--message"])).is_err());
    }

    #[test]
    fn no_prompt_while_the_log_is_off_or_the_broker_too_old_for_it() {
        let off = AgentLog {
            problem: Some("unable to open database file".into()),
            ..AgentLog::default()
        };
        assert_eq!(
            log_problem(Ok(off)).as_deref(),
            Some("unable to open database file")
        );
        let message = "unknown variant `log_read`".into();
        let old = log_problem(Err(Error::UnknownRequest { message })).unwrap();
        assert!(old.contains("older than this program"));
        // Neither says that an entry would fail.
        assert_eq!(log_problem(Ok(AgentLog::default())), None);
        assert_eq!(log_problem(Err(Error::Protocol("busy"))), None);
    }

    #[test]
    fn a_line_stays_one_line() {
        let entry = LogEntry {
            id: 3,
            at_ms: 0,
            owner: agent(Some("Codex")).unwrap(),
            sent_from: None,
            note: LogNote {
                level: LogLevel::Destructive,
                message: "Clean\nup".into(),
                command: Some("rm a\nrm b".into()),
                host: Some("db-01".into()),
                folder: None,
                task: None,
            },
            result: Some(LogResult {
                ok: false,
                exit_code: Some(1),
                message: Some("denied".into()),
            }),
            finished_ms: Some(1),
        };
        assert_eq!(
            line(&entry),
            "#3  DESTRUCTIVE  Codex  db-01  rm a rm b  # Clean up  failed (exit 1): denied"
        );
    }
}
