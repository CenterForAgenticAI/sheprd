//! `sheprd-acp chat-tell`: hands a chat the news of the automatic move its
//! agent asked for, exactly once however often the caller tries. And
//! `sheprd-acp chat-moved`: tells a chat that it goes on on another computer.

use std::{io::Read, time::Duration};

use anyhow::Context as _;
use sheprd_chat_protocol::{Command, CommandId, EndpointId, MoveNews, Rejection};
use uuid::Uuid;

/// The most JSON read from standard input.
const MAX_NEWS: u64 = 64 * 1024;
/// Seconds before each try: a chat that just started may not answer yet.
const TRIES: [u64; 4] = [0, 1, 5, 15];
/// How long a chat that moved has to pass that on before it is closed.
const PASS_ON: Duration = Duration::from_millis(500);
/// Marks the ids of the plain prompt an older chat program takes instead.
const PLAIN: u128 = 1 << 64;

pub(super) fn run(endpoint: &EndpointId, id: CommandId, input: impl Read) -> anyhow::Result<()> {
    let news: MoveNews = serde_json::from_reader(input.take(MAX_NEWS)).context("not move news")?;
    let address =
        sheprd_chat_protocol::endpoint_address(endpoint).context("no chat socket directory")?;
    tell(id, &news, std::thread::sleep, |id, command| {
        crate::session::ask(&address, id, command)
    })
}

pub(super) fn moved(endpoint: &EndpointId) -> anyhow::Result<()> {
    let address =
        sheprd_chat_protocol::endpoint_address(endpoint).context("no chat socket directory")?;
    match crate::session::ask(&address, CommandId::random(), Command::MovedAway)? {
        None => {
            std::thread::sleep(PASS_ON);
            Ok(())
        }
        Some(rejection) => Err(rejection.into()),
    }
}

/// Sends `news` through `ask`. Every id follows from `id` and the answers
/// so far, which the chat repeats, so telling it again with the same `id`
/// after a lost answer changes nothing.
fn tell(
    id: CommandId,
    news: &MoveNews,
    wait: impl Fn(Duration),
    mut ask: impl FnMut(CommandId, Command) -> std::io::Result<Option<Rejection>>,
) -> anyhow::Result<()> {
    let mut plain = false;
    let mut fuller = 0;
    let mut last = anyhow::anyhow!("the chat did not answer");
    for pause in TRIES {
        wait(Duration::from_secs(pause));
        loop {
            let mark = fuller | if plain { PLAIN } else { 0 };
            let id = CommandId(Uuid::from_u128(id.0.as_u128() ^ mark));
            let command = if plain {
                Command::Prompt {
                    text: news.prompt(),
                    attachments: Vec::new(),
                    origin: None,
                }
            } else {
                Command::HearMove { news: news.clone() }
            };
            match ask(id, command) {
                Ok(None) => return Ok(()),
                Ok(Some(Rejection::Unsupported)) if !plain => {
                    plain = true;
                    continue;
                }
                // The chat answers an id it refused with the same refusal.
                Ok(Some(rejection @ Rejection::QueueFull)) => {
                    fuller += 1;
                    last = rejection.into();
                }
                Ok(Some(rejection)) => return Err(rejection.into()),
                Err(error) => last = error.into(),
            }
            break;
        }
    }
    Err(last)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
