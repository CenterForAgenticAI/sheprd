//! `host rank`: a line per host, best first.
use crate::control::protocol::hosts::{HostRank, RankedHost, RepositoryState, TeleportBlock};

pub(in crate::control::client::hosts) fn rank(rank: &HostRank) -> String {
    let what = match (&rank.repository, &rank.branch) {
        (Some(repository), Some(branch)) => format!("{repository} ({branch})"),
        (Some(repository), None) => repository.clone(),
        (None, _) => "This workspace, not a Git checkout,".to_owned(),
    };
    let mut lines = vec![format!(
        "{what} is on {}; hosts by room, best first:",
        rank.host
    )];
    lines.extend(rank.hosts.iter().map(line));
    lines.join("\n")
}

fn line(host: &RankedHost) -> String {
    let mut parts = vec![state(host)];
    if host.online {
        parts.push(match host.working_agents {
            1 => "1 agent working".to_owned(),
            count => format!("{count} agents working"),
        });
    }
    if !host.own {
        parts.push(
            match host.repository {
                RepositoryState::Present => "has the repository",
                RepositoryState::Missing => "repository missing",
                RepositoryState::Unknown => "repository unknown",
            }
            .to_owned(),
        );
    }
    let block = match host.teleport_block {
        Some(TeleportBlock::OwnHost) => String::new(),
        Some(block) => format!("; cannot teleport there: {}", reason(block)),
        None => "; can teleport there".to_owned(),
    };
    format!(
        "{} {} ({}): {}{block}",
        if host.own { ">" } else { " " },
        host.label,
        host.id,
        parts.join(", ")
    )
}

/// The host's room, or why there is no saying.
fn state(host: &RankedHost) -> String {
    if host.paused {
        return "paused".to_owned();
    }
    if !host.online {
        return "offline".to_owned();
    }
    let Some(score) = host.score.filter(|_| host.sampled) else {
        return match &host.sample_error {
            Some(error) => format!("load unknown ({error})"),
            None => "load not sampled yet".to_owned(),
        };
    };
    let mut text = format!("score {score:.1}");
    if let (Some(spare), Some(cores)) = (host.spare_cores, host.cores) {
        text += &format!(", {spare:.1} of {cores} cores spare");
    }
    if let Some(cpu) = host.cpu_percent {
        text += &format!(", CPU {cpu:.0}%");
    }
    if let Some(load) = host.load5 {
        text += &format!(", load {load:.1}");
    }
    if let Some(memory) = host.memory_percent {
        text += &format!(", memory {memory:.0}%");
    }
    text
}

fn reason(block: TeleportBlock) -> &'static str {
    match block {
        TeleportBlock::OwnHost => "the work is there already",
        TeleportBlock::Unsupported => "Teleport needs Linux or macOS on this computer",
        TeleportBlock::NotLinkedWorktree => "only a linked Git worktree can move",
        TeleportBlock::SourceNotScriptable => "Sheprd cannot run scripts on the host it is on",
        TeleportBlock::Moving => "the window is moving other work",
        TeleportBlock::Paused => "it is paused",
        TeleportBlock::NotScriptable => "Sheprd cannot run scripts on it",
        TeleportBlock::SameMachine => {
            "it is the machine the work is on, under another name or session"
        }
        TeleportBlock::Offline => "it is offline",
    }
}
