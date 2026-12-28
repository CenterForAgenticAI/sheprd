use super::*;
use crate::control::protocol::hosts::{HostRank, RankedHost, RepositoryState, TeleportBlock};

fn host(id: &str, score: Option<f32>) -> RankedHost {
    RankedHost {
        id: id.into(),
        label: id.to_uppercase(),
        own: false,
        online: true,
        paused: false,
        sampled: score.is_some(),
        sample_error: None,
        score,
        spare_cores: score.map(|_| 14.),
        cpu_percent: score.map(|_| 12.4),
        cores: score.map(|_| 16),
        load5: score.map(|_| 2.),
        memory_percent: score.map(|_| 40.),
        working_agents: 1,
        repository: RepositoryState::Present,
        teleport: true,
        teleport_block: None,
    }
}

#[test]
fn a_ranking_reads_a_line_per_host_and_never_calls_an_unsampled_one_idle() {
    let blocked = |host: RankedHost, block| RankedHost {
        teleport: false,
        teleport_block: Some(block),
        ..host
    };
    let rank = HostRank {
        host: "LOCAL".into(),
        repository: Some("app".into()),
        branch: Some("feature".into()),
        hosts: vec![
            host("box", Some(13.5)),
            blocked(
                RankedHost {
                    own: true,
                    ..host("local", Some(1.))
                },
                TeleportBlock::OwnHost,
            ),
            RankedHost {
                repository: RepositoryState::Missing,
                working_agents: 0,
                ..host("new", None)
            },
            blocked(
                RankedHost {
                    online: false,
                    paused: true,
                    repository: RepositoryState::Unknown,
                    ..host("farm", None)
                },
                TeleportBlock::Paused,
            ),
        ],
    };
    assert_eq!(
        text::rank(&rank),
        "app (feature) is on LOCAL; hosts by room, best first:\n  \
         BOX (box): score 13.5, 14.0 of 16 cores spare, CPU 12%, load 2.0, memory 40%, \
         1 agent working, has the repository; can teleport there\n\
         > LOCAL (local): score 1.0, 14.0 of 16 cores spare, CPU 12%, load 2.0, memory 40%, \
         1 agent working\n  \
         NEW (new): load not sampled yet, 0 agents working, repository missing; can teleport there\n  \
         FARM (farm): paused, repository unknown; cannot teleport there: it is paused"
    );
}

#[test]
fn host_help_describes_the_ranking() {
    let help = super::super::super::help::usage(Some("host"));
    assert!(help.contains("sheprd host rank"), "{help}");
}
