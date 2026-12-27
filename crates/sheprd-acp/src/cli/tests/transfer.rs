use super::*;
use crate::transfer::Command;

#[test]
fn chat_transfer_commands_take_one_checked_argument() {
    let endpoint = sheprd_chat_protocol::EndpointId::random();
    let thread = sheprd_chat_protocol::thread::ThreadId::random();
    let parsed = |name: &str, value: &str| match parse(args(&[name, value])) {
        Ok(Parsed::Transfer(command)) => command,
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(
        parsed("chat-state", endpoint.as_str()),
        Command::State(endpoint)
    );
    assert_eq!(
        parsed("chat-export", &thread.to_string()),
        Command::Export(thread)
    );
    assert_eq!(
        parsed("chat-import", "/work/app"),
        Command::Import("/work/app".into())
    );

    for name in ["chat-state", "chat-export", "chat-import"] {
        assert!(matches!(parse(args(&[name])), Err(Error::MissingValue(_))));
        assert!(matches!(parse(args(&[name, "--help"])), Ok(Parsed::Help)));
    }
    assert!(matches!(
        parse(args(&["chat-export", "../threads/x"])),
        Err(Error::InvalidThread(_))
    ));
    assert!(matches!(
        parse(args(&["chat-import", "/work", "extra"])),
        Err(Error::UnknownOption(_))
    ));
}
