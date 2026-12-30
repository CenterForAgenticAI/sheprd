use super::*;

#[test]
fn quota_accepts_shared_options_and_rejects_extra_arguments() {
    let parsed = LaunchOptions::parse(["pr", "quota", "--json", "--window", "7"]).unwrap();
    assert_eq!(
        parsed.mode,
        LaunchMode::Control(control::Invocation {
            command: control::ControlCommand::Pr(control::PrCommand::Quota),
            json: true,
            window: Some(7),
        })
    );
    assert!(LaunchOptions::parse(["pr", "quota", "extra"]).is_err());
    for (args, hours) in [
        (&["pr", "calls"][..], 1),
        (&["pr", "calls", "--hours", "24"], 24),
    ] {
        let parsed = LaunchOptions::parse(args).unwrap();
        assert!(matches!(
            parsed.mode,
            LaunchMode::Control(control::Invocation {
                command: control::ControlCommand::Pr(control::PrCommand::Calls { hours: found }),
                ..
            }) if found == hours
        ));
    }
    assert!(LaunchOptions::parse(["pr", "calls", "--hours", "0"]).is_err());
}

#[test]
fn a_pull_requests_description_is_one_verb_without_arguments() {
    let parsed = LaunchOptions::parse(["pr", "description", "--json"]).unwrap();
    assert_eq!(
        parsed.mode,
        LaunchMode::Control(control::Invocation {
            command: control::ControlCommand::Pr(control::PrCommand::Description),
            json: true,
            window: None,
        })
    );
    assert!(LaunchOptions::parse(["pr", "description", "7"]).is_err());
}
