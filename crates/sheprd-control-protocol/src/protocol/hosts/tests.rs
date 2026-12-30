#![allow(clippy::unwrap_used)]
use super::*;
use crate::protocol::{Call, Caller, MAX_WAIT_SECONDS, Request, Response};

mod automation;
mod calls;
mod create;
mod local_ports;
mod metrics;
mod pause_tag;
mod quota;
mod rank;
mod security;
mod stack;

#[test]
fn host_requests_have_a_stable_wire_form() {
    let request = Request::Host(Call {
        caller: Caller::default(),
        op: HostOp::Forward { port: 3000 },
    });
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(
        text,
        r#"{"method":"host","caller":{"pane_id":null,"workspace_id":null,"daemon_socket":null},"op":{"op":"forward","port":3000}}"#
    );
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    for op in [
        HostOp::List,
        HostOp::Select {
            id: "devbox".into(),
        },
        HostOp::Pr,
        HostOp::PrComments,
        HostOp::PrDescription,
        HostOp::PrOpen,
        HostOp::Ports,
        HostOp::Unforward { port: 1 },
        HostOp::OpenPort { port: 8080 },
        HostOp::Usage,
        HostOp::UsagePick,
        HostOp::System,
        HostOp::Capacity { range: None },
        HostOp::Metrics { range: None },
        HostOp::Metrics {
            range: Some(MetricsRange::SixHours),
        },
        HostOp::Capacity {
            range: Some(CapacityRange::Quarter),
        },
        HostOp::Security,
        HostOp::Cloud,
        HostOp::CloudSetup { id: "w1".into() },
        HostOp::UpdateAll,
        HostOp::Setup,
    ] {
        let request = Request::Host(Call {
            caller: Caller::default(),
            op,
        });
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }
}

#[test]
fn unknown_host_operations_and_fields_are_rejected() {
    for invalid in [
        r#"{"method":"host","caller":{},"op":{"op":"destroy"}}"#,
        r#"{"method":"host","caller":{},"op":{"op":"forward"}}"#,
        r#"{"method":"host","caller":{},"op":{"op":"forward","port":70000}}"#,
        r#"{"method":"host","caller":{},"op":{"op":"select","id":"a","all":true}}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn only_waiting_operations_extend_the_answer_timeout() {
    let wait = |op| {
        Request::Host(Call {
            caller: Caller::default(),
            op,
        })
        .wait_seconds()
    };
    assert_eq!(wait(HostOp::PrComments), COMMENTS_WAIT_SECONDS);
    assert_eq!(wait(HostOp::OpenPort { port: 80 }), FORWARD_WAIT_SECONDS);
    assert_eq!(wait(HostOp::Pr), 0);
    assert!(COMMENTS_WAIT_SECONDS.max(FORWARD_WAIT_SECONDS) <= MAX_WAIT_SECONDS);
}

#[test]
fn host_replies_round_trip() {
    let pr = PrInfo {
        number: 8,
        url: "https://github.com/example/project/pull/8".into(),
        title: "Title".into(),
        state: "Open".into(),
        draft: false,
        head: "feature".into(),
        base: "main".into(),
        additions: 1,
        deletions: 2,
        changed_files: 3,
        review: Some("Review required".into()),
        merge_status: None,
        checks: vec![CheckInfo {
            name: "test".into(),
            outcome: "passed".into(),
        }],
        stack: None,
        queue: None,
    };
    for reply in [
        Reply::Pr {
            pr: Some(Box::new(pr)),
            note: None,
        },
        Reply::Pr {
            pr: None,
            note: Some("Still looking".into()),
        },
        Reply::Comments {
            comments: vec![CommentInfo {
                author: "octocat".into(),
                kind: "approved".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
                body: "Looks good".into(),
            }],
        },
        Reply::Ports(Box::new(Ports {
            host: "Local".into(),
            workspace: "w_1".into(),
            listening: vec![PortInfo {
                port: 3000,
                bind: "*:3000".into(),
                process: Some("node".into()),
                local_url: Some("http://localhost:3000/".into()),
            }],
            forwards: vec![ForwardInfo {
                host: "me@devbox".into(),
                port: 5173,
                state: "ended".into(),
                local_url: None,
                reason: Some("ssh exited".into()),
            }],
            note: None,
        })),
        Reply::Usage {
            host: "Local".into(),
            usage: vec![UsageInfo {
                provider: "Claude".into(),
                account: None,
                plan: Some("Max".into()),
                windows: vec![UsageWindow {
                    label: "Session".into(),
                    used_percent: 12.5,
                    resets_in_seconds: Some(60),
                }],
                error: None,
            }],
            note: None,
        },
        Reply::UsagePick(Box::new(UsagePick {
            host: "Local".into(),
            agent: Some("codex".into()),
            instead_of: Some("claude".into()),
            reason: Some("Claude is 87% used, resets in 2h 10m".into()),
            candidates: vec![AgentRoom {
                agent: "claude".into(),
                room: RoomState::Tight,
                used_percent: Some(87.),
                resets_in_seconds: Some(7800),
                runs_out_in_seconds: None,
            }],
            note: None,
        })),
        Reply::System {
            load: None,
            note: Some("Not sampled".into()),
        },
        Reply::Capacity(Box::new(Capacity {
            range: CapacityRange::Week,
            step_seconds: 4 * 3600,
            end: 1_765_000_000,
            hosts: vec![CapacityHost {
                id: "local".into(),
                host: "MacBook Pro".into(),
                verdict: CapacityVerdict::Tight,
                reason: CapacityReason::Filling {
                    metric: CapacityMetric::Memory,
                    months: 4,
                },
                cpu_peak: Some(61),
                memory_peak: None,
                cpu: vec![Some(40), None],
                memory: vec![None, Some(70)],
            }],
            note: None,
        })),
        Reply::Setup {
            hosts: vec!["Studio".into(), "Dev".into()],
        },
        Reply::UpdateAll {
            targets: vec![UpdateTarget {
                host: "Studio".into(),
                local: false,
                current: Some("20261101.1".into()),
                latest: Some("20261109.2".into()),
                offered: true,
            }],
            skipped: vec![UpdateSkipped {
                host: "Dev".into(),
                reason: "updates are off in that build".into(),
            }],
        },
    ] {
        let response = Response::Host { reply };
        let text = serde_json::to_string(&response).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
    }
}

#[test]
fn capacity_ranges_use_their_cli_names_and_at_most_48_steps() {
    let names: Vec<String> = CapacityRange::ALL
        .iter()
        .map(|range| serde_json::to_string(range).unwrap())
        .collect();
    assert_eq!(names, [r#""24h""#, r#""7d""#, r#""30d""#, r#""90d""#]);
    assert_eq!(CapacityRange::parse("90d"), Some(CapacityRange::Quarter));
    assert_eq!(CapacityRange::parse("1y"), None);
    // 30 minutes, 4 hours, a day, 2 days.
    let steps: Vec<(u64, u64)> = CapacityRange::ALL
        .iter()
        .map(|range| (range.step_seconds() / 60, range.steps()))
        .collect();
    assert_eq!(steps, [(30, 48), (240, 42), (1440, 30), (2880, 45)]);
    let reason = serde_json::to_string(&CapacityReason::Full {
        metric: CapacityMetric::Cpu,
        days: 9,
        of: 30,
    })
    .unwrap();
    assert_eq!(
        reason,
        r#"{"reason":"full","metric":"cpu","days":9,"of":30}"#
    );
}
