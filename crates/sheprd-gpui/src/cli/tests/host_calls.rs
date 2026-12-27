use super::*;

#[test]
fn host_calls_accepts_shared_options_and_rejects_extra_arguments() {
    let parsed = LaunchOptions::parse(["host", "calls", "--json"]).unwrap();
    assert_eq!(
        parsed.mode,
        LaunchMode::Control(control::Invocation {
            command: control::ControlCommand::Host(control::HostCommand::Calls),
            json: true,
            window: None,
        })
    );
    assert!(LaunchOptions::parse(["host", "calls", "studio"]).is_err());
}
