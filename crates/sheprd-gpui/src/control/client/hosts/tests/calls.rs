use super::*;
use crate::control::protocol::hosts::{CallTally, FeatureCalls, HostCalls};

#[test]
fn calls_list_each_host_with_its_features_in_columns() {
    let tally = |last_minute, total, failed| CallTally {
        last_minute,
        total,
        failed,
        unknown: 5,
    };
    let host = |host: &str, target: &str| HostCalls {
        host: host.into(),
        targets: vec![target.into()],
        tally: tally(12, 340, 2),
        features: vec![FeatureCalls {
            feature: "gpui/chat/link".into(),
            tally: tally(12, 340, 2),
        }],
    };
    assert_eq!(
        text::calls(&[host("Studio", "me@studio"), host("box", "box")]),
        "Studio (me@studio)\n \
         last minute    total   failed  unknown\n          \
         12      340        2        5  all\n          \
         12      340        2        5  gpui/chat/link\n\
         \n\
         box\n \
         last minute    total   failed  unknown\n          \
         12      340        2        5  all\n          \
         12      340        2        5  gpui/chat/link"
    );
    assert_eq!(text::calls(&[]), "No SSH commands since Sheprd started");
}
