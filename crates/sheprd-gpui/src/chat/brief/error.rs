//! Why a brief could not be handed to a new chat.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("Could not copy the brief to the chat's host: {0}")]
    Copy(#[source] std::sync::Arc<crate::Error>),
    #[error("The chat's host did not name the brief's copy")]
    CopyPath,
    #[error("Could not create the brief's file")]
    Create(#[source] std::io::Error),
    #[error(
        "The chat's host has no sheprd-acp that takes briefs; install or update it there to start a chat with one"
    )]
    HostUnsupported,
    #[error("Could not keep the brief's file")]
    Keep(#[source] std::io::Error),
    #[error("A brief is copied only once, and only to another host")]
    NotRemote,
    #[error("Could not ask the chat's host whether its sheprd-acp takes briefs")]
    Probe(#[source] std::io::Error),
    #[error("This computer's sheprd-acp predates briefs; update Sheprd to start a chat with one")]
    Unsupported,
    #[error("Could not write the brief's file")]
    Write(#[source] std::io::Error),
    // keep-sorted end
}
