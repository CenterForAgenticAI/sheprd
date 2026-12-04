//! An issue or pull request dispatch offers a chat only when this machine's
//! `herdr-acp` takes the brief that carries the prompt: an older one found
//! on `PATH` would refuse `--brief-file` and start nothing.

use super::overlay::open;
use crate::chat::start;
use gpui::TestAppContext;
use sheprd_client::ConnectTarget;

#[gpui::test]
fn a_dispatch_chat_needs_a_program_that_takes_briefs(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        view.config.features.acp_chats = true;
        view.chats.program = start::Program::Found("/opt/herdr-acp".into());
        view.chats.program_briefs = false;
        assert!(view.orchestrator_chats().is_none());
        view.chats.program_briefs = true;
        let chats = view.orchestrator_chats().unwrap();
        assert_eq!(chats.program, std::path::Path::new("/opt/herdr-acp"));
        // Off in Settings, none is offered whatever the program takes.
        view.config.features.acp_chats = false;
        assert!(view.orchestrator_chats().is_none());
    });
}
