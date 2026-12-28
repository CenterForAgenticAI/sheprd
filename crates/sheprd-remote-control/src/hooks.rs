//! Webhooks between the two daemons (`docs/webhooks-plan.md`): remote
//! control receives a delivery through its relay and hands it, over the
//! automation daemon's `hooks.sock`, to `sheprd-automate`, which answers
//! with the HTTP status the sender sees. Remote control only carries the
//! request; which hook a token names, and what it starts, is the automation
//! daemon's to decide.
//!
//! One delivery per connection, framed as a relay hands one to this
//! computer ([`sheprd_relay::hooks`]): the [`Delivery`], then its body; the
//! automation daemon answers with one [`Answer`].

pub use sheprd_relay::hooks::{
    Answer, Delivery, MAX_ANSWER, MAX_BODY, MAX_HEADER_BYTES, MAX_HEADERS, MAX_META, TOKEN_LEN,
    accepted_type, decode_answer, encode_delivery, read_delivery, valid_token, write_answer,
};

use sheprd_relay::{Endpoint, RouteId};

/// Where a delivery is sent: `POST /h/{token}` at the computer's own name,
/// or after its path on a relay that takes webhooks for it.
pub const PATH_PREFIX: &str = "/h/";

/// Characters of a hooks label: 50 random bits in base32.
const LABEL_LEN: usize = 10;

/// Whether `host` is where a Sheprd computer takes webhooks, as
/// [`url_host`] writes it.
pub fn valid_host(host: &str) -> bool {
    match host.rsplit_once(RELAYED) {
        Some((relay, route)) => valid_relay(relay) && RouteId::parse(route).is_some(),
        None => valid_name(host),
    }
}

/// What stands between a relay's address and a computer's route in the
/// webhooks address the relay gives it.
const RELAYED: &str = "/hooks/";

/// Whether `host` is `HOOKS.HOST.ZONE` in lowercase, a computer's own name
/// under a relay's web zone.
fn valid_name(host: &str) -> bool {
    let mut parts = host.splitn(3, '.');
    let (Some(label), Some(computer), Some(zone)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    host.len() <= sheprd_relay::web_share::MAX_NAME
        && label.len() == LABEL_LEN
        && label
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7'))
        && sheprd_relay::web_share::HostLabel::parse(computer)
            .is_some_and(|parsed| parsed.as_str() == computer)
        && sheprd_relay::web_share::Zone::parse(zone).is_some_and(|parsed| parsed.as_str() == zone)
}

/// Whether `relay` is a relay's address without its `https://`, written as
/// [`Endpoint`] writes it.
fn valid_relay(relay: &str) -> bool {
    relay.len() <= sheprd_relay::web_share::MAX_NAME
        && Endpoint::parse(&format!("https://{relay}"))
            .is_ok_and(|parsed| parsed.to_string().strip_prefix("https://") == Some(relay))
}

/// Which computer's address `base` is, the address a hook's token
/// completes: its own name, `HOOKS.HOST.ZONE`, or `RELAY/hooks/ROUTE` on a
/// relay that takes webhooks for it, without the secret that follows.
pub fn base_host(base: &str) -> Option<String> {
    let base = base.strip_prefix("https://")?.strip_suffix(PATH_PREFIX)?;
    let host = match base.rsplit_once(RELAYED) {
        Some((relay, rest)) => {
            let (route, secret) = rest.split_once('/')?;
            // Tokens and secrets have one shape: 32 bytes, base64url.
            if !valid_token(secret) {
                return None;
            }
            format!("{}{RELAYED}{route}", relay.to_ascii_lowercase())
        }
        None => base.to_ascii_lowercase(),
    };
    valid_host(&host).then_some(host)
}

/// Which computer a hook's URL is sent to, as [`base_host`] names it, when
/// it has the shape of one some Sheprd computer made: its address, a token,
/// and nothing after.
pub fn url_host(url: &str) -> Option<String> {
    let start = url.len().checked_sub(TOKEN_LEN)?;
    let (base, token) = url.split_at_checked(start)?;
    valid_token(token).then(|| base_host(base))?
}

#[cfg(test)]
mod tests;
