use super::*;

#[test]
fn calls_have_a_stable_wire_form() {
    assert_eq!(
        serde_json::to_value(HostOp::Calls).unwrap(),
        serde_json::json!({"op": "calls"})
    );
    let tally = CallTally {
        last_minute: 3,
        total: 40,
        failed: 1,
        unknown: 2,
    };
    let reply = Reply::Calls {
        hosts: vec![HostCalls {
            host: "Studio".into(),
            targets: vec!["me@studio".into()],
            tally,
            features: vec![FeatureCalls {
                feature: "gpui/chat/link".into(),
                tally,
            }],
        }],
    };
    let value = serde_json::to_value(&reply).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "calls",
            "hosts": [{
                "host": "Studio",
                "targets": ["me@studio"],
                "last_minute": 3,
                "total": 40,
                "failed": 1,
                "unknown": 2,
                "features": [{
                    "feature": "gpui/chat/link",
                    "last_minute": 3,
                    "total": 40,
                    "failed": 1,
                    "unknown": 2,
                }],
            }],
        })
    );
    assert_eq!(serde_json::from_value::<Reply>(value).unwrap(), reply);
}
