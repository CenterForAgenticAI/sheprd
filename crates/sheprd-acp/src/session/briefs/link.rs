//! A started chat's hold on the chat that started it: a connection to that
//! chat's attach socket, kept for as long as this program runs. Closing a
//! pane kills the program before it could say so, but the system closes its
//! connections however it ends, which tells the creator
//! ([`super::children`]).

use std::{
    io::{BufReader, BufWriter, Write},
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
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
/// The wait for a creator whose program is too old to take the chat.
const OLDER: Duration = Duration::from_secs(10 * 60);
const CONNECT: Duration = Duration::from_secs(5);

/// Where the creator listens now, and what it is told. A wait to connect
/// again ends when that changes.
#[derive(Clone, Debug)]
pub(in crate::session) struct Link(Arc<(Mutex<Creator>, Condvar)>);

#[derive(Debug)]
struct Creator {
    endpoint: EndpointId,
    chat: StartedChat,
    /// It wrote to this chat since the thread last connected.
    wrote: bool,
}

/// What an updated program needs to go on holding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(in crate::session) struct HeldCreator {
    pub endpoint: EndpointId,
    pub finished: bool,
    pub task: Option<String>,
}

impl Link {
    pub(super) fn held(&self) -> HeldCreator {
        let creator = self.lock();
        HeldCreator {
            endpoint: creator.endpoint.clone(),
            finished: creator.chat.finished,
            task: creator.chat.task.clone(),
        }
    }

    /// Starts holding on to the chat at `endpoint` as `chat`, on a thread that
    /// lasts as long as the program.
    pub(super) fn start(endpoint: EndpointId, chat: StartedChat) -> Self {
        let link = Self::new(endpoint, chat);
        let followed = link.clone();
        // Without the thread the creator only misses that this chat closed.
        let _ = std::thread::Builder::new()
            .name("sheprd-creator-link".into())
            .spawn(move || {
                let mut wait = FIRST;
                loop {
                    let (endpoint, chat) = followed.next();
                    if let Some(address) = endpoint_address(&endpoint) {
                        match hold(&address, &chat) {
                            Ok(Held::Lost) => wait = FIRST,
                            Ok(Held::Refused) | Err(_) => {}
                            // It may be updated in place.
                            Ok(Held::Unsupported) => wait = OLDER,
                        }
                    }
                    wait = if followed.wait(wait) {
                        FIRST
                    } else {
                        (wait * 2).min(LONGEST)
                    };
                }
            });
        link
    }

    pub(in crate::session) fn new(endpoint: EndpointId, chat: StartedChat) -> Self {
        let creator = Creator {
            endpoint,
            chat,
            wrote: false,
        };
        Self(Arc::new((Mutex::new(creator), Condvar::new())))
    }

    /// Whom to connect to now, and as what.
    fn next(&self) -> (EndpointId, StartedChat) {
        let mut creator = self.lock();
        creator.wrote = false;
        (creator.endpoint.clone(), creator.chat.clone())
    }

    /// Waits `long`, or until the creator writes; says whether it did.
    pub(in crate::session) fn wait(&self, long: Duration) -> bool {
        let quiet = |creator: &mut Creator| !creator.wrote;
        let waited = (self.0.1).wait_timeout_while(self.lock(), long, quiet);
        waited.unwrap_or_else(PoisonError::into_inner).0.wrote
    }

    /// The creator runs at `endpoint` since, and gave the chat more to do.
    pub(in crate::session) fn address(&self, endpoint: EndpointId) {
        let mut creator = self.lock();
        creator.endpoint = endpoint;
        creator.chat.finished = false;
        creator.wrote = true;
        self.0.1.notify_all();
    }

    /// The chat reported its task finished.
    pub(super) fn finished(&self) {
        self.lock().chat.finished = true;
    }

    fn lock(&self) -> MutexGuard<'_, Creator> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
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
