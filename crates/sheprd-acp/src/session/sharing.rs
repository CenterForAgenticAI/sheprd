//! Who shares this chat with guests now, as the remote control daemon says
//! over its connection, for the agent's next note ([`crate::context`]). A
//! connection's shares go with it: without one, guests are sent nothing.

use super::{ConnId, Session, Update};
use sheprd_chat_protocol::Rejection;
use uuid::Uuid;

/// The most shares kept for one connection; the daemon allows 8 in all.
const MAX_SHARES: usize = 16;

/// The live shares one connection announced, and whether guests of each see
/// tool calls.
#[derive(Default)]
pub(super) struct Shares(Vec<(Uuid, bool)>);

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn set_shared(
        &mut self,
        conn: ConnId,
        share: Uuid,
        on: bool,
        tools: bool,
    ) -> Result<(), Rejection> {
        let shares = &mut self
            .subscribers
            .iter_mut()
            .find(|s| s.conn == conn)
            .ok_or(Rejection::Unsupported)?
            .shares
            .0;
        shares.retain(|(id, _)| *id != share);
        if on {
            if shares.len() == MAX_SHARES {
                return Err(Rejection::NotReady);
            }
            shares.push((share, tools));
        }
        Ok(())
    }

    /// Whether guests see the chat now, and if so, whether any sees its
    /// tool calls.
    pub(super) fn shared(&self) -> Option<bool> {
        self.subscribers
            .iter()
            .flat_map(|s| &s.shares.0)
            .map(|(_, tools)| *tools)
            .reduce(|any, tools| any || tools)
    }
}
