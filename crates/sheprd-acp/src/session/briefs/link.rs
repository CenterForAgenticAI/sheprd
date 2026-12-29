//! A started chat's hold on the chat that started it: a connection to that
//! chat's attach socket, kept for as long as this program runs. Closing a
//! pane kills the program before it could say so, but the system closes its
//! connections however it ends, which tells the creator
//! ([`super::children`]).

use std::{
    io::{BufReader, BufWriter, Write},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Command, CommandId, EndpointId, REVISION, Rejection, ServerMessage,
    StartedChat, VERSION, endpoint_address, read_frame, write_frame,
};
use sheprd_client::private_endpoint::Connection;

/// The first wait before connecting again, doubled up to [`LONGEST`]. Well
/// within the time a creator allows before it takes the chat for closed.
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
const CONNECT: Duration = Duration::from_secs(5);

/// Where the creator listens now, and what it is told.
#[derive(Clone, Debug)]
pub(in crate::session) struct Link(Arc<Mutex<(EndpointId, StartedChat)>>);

/// What an updated program needs to go on holding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(in crate::session) struct HeldCreator {
    pub endpoint: EndpointId,
    pub finished: bool,
    pub task: Option<String>,
}

impl Link {
    pub(super) fn held(&self) -> HeldCreator {
        let link = self.lock();
        HeldCreator {
            endpoint: link.0.clone(),
            finished: link.1.finished,
            task: link.1.task.clone(),
        }
    }

    /// Starts holding on to the chat at `creator` as `chat`, on a thread that
    /// lasts as long as the program.
    pub(super) fn start(creator: EndpointId, chat: StartedChat) -> Self {
        let link = Self(Arc::new(Mutex::new((creator, chat))));
        let followed = link.clone();
        // Without the thread the creator only misses that this chat closed.
        let _ = std::thread::Builder::new()
            .name("sheprd-creator-link".into())
            .spawn(move || {
                let mut wait = FIRST;
                loop {
                    let (creator, chat) = followed.lock().clone();
                    if let Some(address) = endpoint_address(&creator) {
                        match hold(&address, &chat) {
                            Ok(Held::Lost) => wait = FIRST,
                            Ok(Held::Refused) | Err(_) => {}
                            Ok(Held::Unsupported) => return,
                        }
                    }
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(LONGEST);
                }
            });
        link
    }

    /// The creator runs at `endpoint` since, and gave the chat more to do.
    pub(super) fn address(&self, endpoint: EndpointId) {
        let mut link = self.lock();
        link.0 = endpoint;
        link.1.finished = false;
    }

    /// The chat reported its task finished.
    pub(super) fn finished(&self) {
        self.lock().1.finished = true;
    }

    fn lock(&self) -> MutexGuard<'_, (EndpointId, StartedChat)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How a hold on the creator ended.
#[derive(Debug, Eq, PartialEq)]
pub(in crate::session) enum Held {
    /// The creator went away or dropped the connection.
    Lost,
    /// It takes nobody now.
    Refused,
    /// Its program is older than this.
    Unsupported,
}

/// Tells the chat at `address` that `chat` runs, and blocks until the
/// connection ends.
pub(in crate::session) fn hold(address: &Path, chat: &StartedChat) -> std::io::Result<Held> {
    let connection = Connection::connect(address, CONNECT)?;
    let (reader, writer, _closer) = connection.split()?;
    let mut reader = BufReader::new(reader);
    let mut writer = BufWriter::new(writer);
    let hello = ClientMessage::Hello {
        client: ClientKind::Cli,
        // Its conversation is of no use here.
        initial_tail: 1,
        lazy_media: true,
        revision: REVISION,
        since: None,
        version: VERSION,
        drafts: false,
        auth: false,
        viewed: false,
    };
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::HoldStartedChat {
            chat: Box::new(chat.clone()),
        },
        id,
    };
    write_frame(&mut writer, &hello).map_err(std::io::Error::other)?;
    write_frame(&mut writer, &command).map_err(std::io::Error::other)?;
    writer.flush()?;
    loop {
        match read_frame(&mut reader) {
            // A creator that takes the chat never answers: it sends nothing
            // more on this connection.
            Ok(Some(ServerMessage::Ack {
                id: acked,
                rejected: Some(rejection),
            })) if acked == id => {
                return Ok(match rejection {
                    Rejection::Unsupported => Held::Unsupported,
                    _ => Held::Refused,
                });
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return Ok(Held::Lost),
        }
    }
}
