use super::*;

#[test]
fn metrics_have_a_stable_wire_form() {
    let op = HostOp::Metrics {
        range: Some(MetricsRange::Hour),
    };
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        serde_json::json!({"op": "metrics", "range": "1h"})
    );
    assert_eq!(op.wait_seconds(), METRICS_WAIT_SECONDS);

    let agents = AgentHistory {
        working: vec![None, Some(3)],
        waiting: vec![None, Some(1)],
        working_seconds: 90,
        waiting_seconds: 30,
    };
    let reply = Reply::Metrics(Box::new(FleetMetrics {
        range: MetricsRange::Hour,
        step_seconds: 60,
        end: 120,
        machines: 1,
        total: agents.clone(),
        hosts: vec![HostMetrics {
            id: "ssh:box".into(),
            host: "box".into(),
            online: true,
            same_as: None,
            fault: Some(MetricsFault::Outdated),
            agents: Some(agents),
            cpu: vec![Some(5)],
            memory: vec![None],
        }],
    }));
    let json = serde_json::to_value(&reply).unwrap();
    assert_eq!(json["kind"], "metrics");
    assert_eq!(json["hosts"][0]["fault"], "outdated");
    assert_eq!(json["total"]["working"], serde_json::json!([null, 3]));
    assert_eq!(serde_json::from_value::<Reply>(json).unwrap(), reply);
}
