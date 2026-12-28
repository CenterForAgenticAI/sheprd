use super::*;

#[test]
fn a_ranking_has_a_stable_wire_form() {
    assert_eq!(
        serde_json::to_value(HostOp::Rank).unwrap(),
        serde_json::json!({"op": "rank"})
    );
    assert_eq!(HostOp::Rank.wait_seconds(), RANK_WAIT_SECONDS);
    let reply = Reply::Rank(Box::new(HostRank {
        host: "Local".into(),
        repository: Some("app".into()),
        branch: Some("feature".into()),
        hosts: vec![RankedHost {
            id: "ssh:box".into(),
            label: "Box".into(),
            own: false,
            online: true,
            paused: false,
            sampled: false,
            sample_error: None,
            score: None,
            spare_cores: None,
            cpu_percent: None,
            cores: None,
            load5: None,
            memory_percent: None,
            working_agents: 2,
            repository: RepositoryState::Missing,
            teleport: false,
            teleport_block: Some(TeleportBlock::NotLinkedWorktree),
        }],
    }));
    let value = serde_json::to_value(&reply).unwrap();
    // What is not known is null, never a zero that reads as an idle host.
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "rank",
            "host": "Local",
            "repository": "app",
            "branch": "feature",
            "hosts": [{
                "id": "ssh:box",
                "label": "Box",
                "own": false,
                "online": true,
                "paused": false,
                "sampled": false,
                "score": null,
                "spare_cores": null,
                "cpu_percent": null,
                "cores": null,
                "load5": null,
                "memory_percent": null,
                "working_agents": 2,
                "repository": "missing",
                "teleport": false,
                "teleport_block": "not_linked_worktree",
            }],
        })
    );
    assert_eq!(serde_json::from_value::<Reply>(value).unwrap(), reply);
}
