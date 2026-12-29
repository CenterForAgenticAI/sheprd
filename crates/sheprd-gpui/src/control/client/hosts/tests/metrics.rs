use super::super::metrics::text;
use crate::control::protocol::hosts::{
    AgentHistory, FleetMetrics, HostMetrics, MetricsFault, MetricsRange,
};

fn host(name: &str, agents: Option<AgentHistory>) -> HostMetrics {
    HostMetrics {
        id: format!("ssh:{name}"),
        host: name.into(),
        online: true,
        same_as: None,
        fault: None,
        cpu: vec![Some(10), Some(100)],
        memory: vec![None, Some(50)],
        agents,
    }
}

#[test]
fn metrics_read_as_a_total_then_each_host() {
    let agents = AgentHistory {
        working: vec![Some(0), Some(4)],
        waiting: vec![None, Some(2)],
        working_seconds: 5400,
        waiting_seconds: 600,
    };
    let metrics = FleetMetrics {
        range: MetricsRange::Hour,
        step_seconds: 60,
        end: 120,
        machines: 1,
        total: agents.clone(),
        hosts: vec![
            host("studio", Some(agents.clone())),
            HostMetrics {
                same_as: Some("studio".into()),
                ..host("studio.local", Some(agents))
            },
            HostMetrics {
                fault: Some(MetricsFault::Outdated),
                ..host("old", None)
            },
            HostMetrics {
                fault: Some(MetricsFault::Unrecorded),
                ..host("off", None)
            },
            HostMetrics {
                fault: Some(MetricsFault::Unidentified),
                ..host("socket", None)
            },
            HostMetrics {
                online: false,
                ..host("away", None)
            },
            host("slow", None),
        ],
    };
    assert_eq!(
        text(&metrics),
        "Last 1h, a step every minute, each its busiest moment\n\n\
         Every machine  1 machine, up to 4 agents at once\n  \
           Working     1.5 h  ▁█\n  \
           Waiting    10 min  ·▄\n\n\
         studio\n  \
           Working     1.5 h  ▁█\n  \
           Waiting    10 min  ·▄\n  \
           CPU          100%  ▁█\n  \
           Memory        50%  ·▄\n\n\
         studio.local  the same machine as studio, counted once\n\n\
         old  no history: install or update Sheprd's remote control service there\n\n\
         off  no history: turn on or restart remote control there\n\n\
         socket  no history: a socket path does not tell which computer it leads to\n\n\
         away  offline\n\n\
         slow  did not answer in time"
    );
}
