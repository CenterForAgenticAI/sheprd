use super::*;

#[test]
fn host_rank_accepts_shared_options_and_rejects_extra_arguments() {
    let parsed = LaunchOptions::parse(["host", "rank", "--json"]).unwrap();
    assert_eq!(
        parsed.mode,
        LaunchMode::Control(control::Invocation {
            command: control::ControlCommand::Host(control::HostCommand::Rank),
            json: true,
            window: None,
        })
    );
    assert!(LaunchOptions::parse(["host", "rank", "studio"]).is_err());
}
