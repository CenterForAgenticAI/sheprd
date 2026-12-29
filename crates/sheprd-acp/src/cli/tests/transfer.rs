use super::*;
use crate::transfer::Command;

#[test]
fn chat_transfer_commands_check_their_arguments() {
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
    assert!(matches!(
        parse(args(&["chat-import", &thread.to_string(), "/work/app"])),
        Ok(Parsed::Transfer(Command::Import(id, folder)))
            if id == thread && folder == std::path::Path::new("/work/app")
    ));

    let id = sheprd_chat_protocol::CommandId::random();
    let endpoint = sheprd_chat_protocol::EndpointId::random();
    assert!(matches!(
        parse(args(&["chat-tell", endpoint.as_str(), &id.0.to_string()])),
        Ok(Parsed::Transfer(Command::Tell(to, told))) if to == endpoint && told == id
    ));
    assert_eq!(
        parsed("chat-moved", endpoint.as_str()),
        Command::Moved(endpoint.clone())
    );
    assert!(matches!(
        parse(args(&["chat-tell", endpoint.as_str(), "once"])),
        Err(Error::InvalidCommandId(_))
    ));

    for name in [
        "chat-state",
        "chat-export",
        "chat-import",
        "chat-moved",
        "chat-tell",
    ] {
        assert!(matches!(parse(args(&[name])), Err(Error::MissingValue(_))));
        assert!(matches!(parse(args(&[name, "--help"])), Ok(Parsed::Help)));
    }
    assert!(matches!(
        parse(args(&["chat-export", "../threads/x"])),
        Err(Error::InvalidThread(_))
    ));
    assert!(matches!(
        parse(args(&["chat-import", "/work", "/work"])),
        Err(Error::InvalidThread(_))
    ));
    assert!(matches!(
        parse(args(&["chat-import", &thread.to_string()])),
        Err(Error::MissingValue(_))
    ));
    assert!(matches!(
        parse(args(&[
            "chat-import",
            &thread.to_string(),
            "/work",
            "extra"
        ])),
        Err(Error::UnknownOption(_))
    ));
}
