//! The local broker's screen recording setting and library.
use super::{parse_options, resolve_socket, resolve_tokens};
use sheprd_machine_broker::recordings;
use sheprd_machine_broker_client::{
    Client,
    protocol::{Owner, OwnerKind, Reply, Request, SettingsChange},
};

pub(super) const USAGE: &str = "\
  sheprd-machine-broker recordings status|on|off [--socket PATH] [--json]
    Record agent VM screens locally, including visible secrets. Stops at takeover.
  sheprd-machine-broker recordings list [--tokens PATH] [--json]
    List saved sessions beside the broker's token file. Replay in Sheprd VM.";

fn request(action: &str) -> Result<Request, String> {
    match action {
        "status" => Ok(Request::Settings),
        "on" | "off" => Ok(Request::UpdateSettings {
            owner: Owner::new("broker-cli-human", "Human CLI", OwnerKind::Human)
                .map_err(|e| e.to_string())?,
            change: SettingsChange::RecordAgents {
                enabled: action == "on",
            },
        }),
        _ => Err(USAGE.into()),
    }
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let opts = parse_options(args)?;
    let [action] = opts.positional.as_slice() else {
        return Err(USAGE.into());
    };
    if action == "list" {
        if opts.socket.is_some() {
            return Err(USAGE.into());
        }
        let path = resolve_tokens(&opts)?.with_file_name(recordings::FILE_NAME);
        let sessions = recordings::list(&path).map_err(|e| e.to_string())?;
        if opts.json {
            println!(
                "{}",
                serde_json::to_string(&sessions).map_err(|e| e.to_string())?
            );
        } else {
            for s in sessions {
                println!(
                    "{}  {}  {}  {}–{} ms  {} pictures",
                    s.id, s.machine, s.agent, s.start_ms, s.end_ms, s.frames
                );
            }
        }
        return Ok(());
    }
    if opts.tokens.is_some() {
        return Err(USAGE.into());
    }
    let request = request(action)?;
    let reply = Client::connect(resolve_socket(&opts)?)
        .and_then(|mut client| client.call(&request))
        .map_err(|e| e.to_string())?;
    let Reply::BrokerSettings {
        settings,
        problem,
        recording_problem,
    } = reply
    else {
        return Err("Expected broker settings".into());
    };
    if let Some(problem) = problem {
        return Err(problem);
    }
    if opts.json {
        println!(
            "{}",
            serde_json::json!({"record_agents": settings.record_agents, "problem": recording_problem})
        );
    } else {
        println!(
            "Agent screen recording is {}",
            if settings.record_agents { "on" } else { "off" }
        );
        if let Some(message) = recording_problem {
            eprintln!("{message}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_on_and_off_change_recording() {
        assert!(matches!(request("status"), Ok(Request::Settings)));
        assert!(request("enable").is_err());
        for (action, value) in [("on", true), ("off", false)] {
            assert!(matches!(request(action), Ok(Request::UpdateSettings {
                change: SettingsChange::RecordAgents { enabled }, owner
            }) if enabled == value && owner.kind == OwnerKind::Human));
        }
    }
}
