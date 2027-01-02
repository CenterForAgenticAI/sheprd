//! The local broker's screen recording setting and library.
use super::{parse_options, resolve_socket, resolve_tokens};
use sheprd_machine_broker::recordings;
use sheprd_machine_broker_client::{
    Client,
    protocol::{Owner, OwnerKind, Reply, Request, SettingsChange},
};

pub(super) const USAGE: &str = "\
  sheprd-machine-broker recordings status|on|off [--socket PATH] [--json]
    Record local MP4 video, including visible secrets. Stops at takeover.
  sheprd-machine-broker recordings limit 256|1024|4096 [--socket PATH] [--json]
    Set storage for completed MP4 files in MiB. Oldest videos are deleted first.
  sheprd-machine-broker recordings list [--tokens PATH] [--json]
    List saved sessions and their MP4 paths. Replay in Sheprd VM.";

fn request(action: &str, limit: Option<&str>) -> Result<Request, String> {
    if action != "limit" && limit.is_some() {
        return Err(USAGE.into());
    }
    match action {
        "status" => Ok(Request::Settings),
        "on" | "off" | "limit" => Ok(Request::UpdateSettings {
            owner: Owner::new("broker-cli-human", "Human CLI", OwnerKind::Human)
                .map_err(|e| e.to_string())?,
            change: if action == "limit" {
                let mib = match limit {
                    Some("256") => 256,
                    Some("1024") => 1024,
                    Some("4096") => 4096,
                    _ => return Err(USAGE.into()),
                };
                SettingsChange::RecordingLimit { mib }
            } else {
                SettingsChange::RecordAgents {
                    enabled: action == "on",
                }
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
    let [action, tail @ ..] = opts.positional.as_slice() else {
        return Err(USAGE.into());
    };
    if tail.len() > 1 || (action != "limit" && !tail.is_empty()) {
        return Err(USAGE.into());
    }
    if action == "list" {
        if opts.socket.is_some() {
            return Err(USAGE.into());
        }
        let path = resolve_tokens(&opts)?.with_file_name(recordings::FILE_NAME);
        let sessions = recordings::list(&path).map_err(|e| e.to_string())?;
        #[derive(serde::Serialize)]
        struct Entry {
            #[serde(flatten)]
            session: recordings::Session,
            path: std::path::PathBuf,
        }
        let mut entries = Vec::new();
        for session in sessions {
            let file = recordings::movie_path(&path, &session.id).map_err(|e| e.to_string())?;
            entries.push(Entry {
                session,
                path: file,
            });
        }
        if opts.json {
            println!(
                "{}",
                serde_json::to_string(&entries).map_err(|e| e.to_string())?
            );
        } else {
            for Entry { session: s, path } in entries {
                println!(
                    "{}  {}  {}–{} ms  {}",
                    s.machine,
                    s.agent,
                    s.start_ms,
                    s.end_ms,
                    path.display()
                );
            }
        }
        return Ok(());
    }
    if opts.tokens.is_some() {
        return Err(USAGE.into());
    }
    let request = request(action, tail.first().map(String::as_str))?;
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
            serde_json::json!({"record_agents": settings.record_agents, "limit_mib":settings.recording_limit_mib(),"problem": recording_problem})
        );
    } else {
        println!(
            "Agent screen recording is {} ({} MiB)",
            if settings.record_agents { "on" } else { "off" },
            settings.recording_limit_mib()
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
        assert!(matches!(request("status", None), Ok(Request::Settings)));
        assert!(request("enable", None).is_err());
        assert!(request("limit", Some("0")).is_err());
        assert!(matches!(
            request("limit", Some("4096")),
            Ok(Request::UpdateSettings {
                change: SettingsChange::RecordingLimit { mib: 4096 },
                ..
            })
        ));
        for (action, value) in [("on", true), ("off", false)] {
            assert!(matches!(request(action,None), Ok(Request::UpdateSettings {
                change: SettingsChange::RecordAgents { enabled }, owner
            }) if enabled == value && owner.kind == OwnerKind::Human));
        }
    }
}
