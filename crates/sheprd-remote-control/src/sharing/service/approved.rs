//! Cards the owner saw in a preview, kept briefly so creating the share
//! publishes exactly that image: a card redrawn at creation could show
//! messages that arrived after the owner looked, in a public image.

use crate::control::sharing::ShareCard;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Previews kept at once: a dialog or two changing its choices.
const MAX: usize = 8;
/// How long a preview stays approvable.
const TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Default)]
pub(crate) struct Approved {
    held: Mutex<Vec<Held>>,
}

#[derive(Debug)]
struct Held {
    token: String,
    pane: String,
    style: ShareCard,
    png: Vec<u8>,
    at: Instant,
}

impl Approved {
    /// Keeps `png`, previewed for `pane` as `style`, and names it.
    pub(crate) fn keep(&self, pane: &str, style: ShareCard, png: Vec<u8>) -> Option<String> {
        let mut token = [0; 16];
        getrandom::fill(&mut token).ok()?;
        let token = URL_SAFE_NO_PAD.encode(token);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|card| card.at.elapsed() < TTL);
        if held.len() >= MAX {
            held.remove(0);
        }
        held.push(Held {
            token: token.clone(),
            pane: pane.to_owned(),
            style,
            png,
            at: Instant::now(),
        });
        Some(token)
    }

    /// The image `token` names, once, if it was previewed for `pane` as
    /// `style` and is still fresh.
    pub(crate) fn take(&self, token: &str, pane: &str, style: ShareCard) -> Option<Vec<u8>> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|card| card.at.elapsed() < TTL);
        let index = held
            .iter()
            .position(|card| card.token == token && card.pane == pane && card.style == style)?;
        Some(held.remove(index).png)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_approved_card_is_taken_once_for_its_own_pane_and_style() {
        let approved = Approved::default();
        let token = approved
            .keep("w1:p1", ShareCard::Transcript, b"png".to_vec())
            .unwrap_or_default();
        assert!(
            approved
                .take(&token, "w1:p2", ShareCard::Transcript)
                .is_none()
        );
        assert!(
            approved
                .take(&token, "w1:p1", ShareCard::Activity)
                .is_none()
        );
        assert_eq!(
            approved.take(&token, "w1:p1", ShareCard::Transcript),
            Some(b"png".to_vec())
        );
        assert!(
            approved
                .take(&token, "w1:p1", ShareCard::Transcript)
                .is_none()
        );
        for n in 0..=MAX {
            let _ = approved.keep(&format!("p{n}"), ShareCard::Activity, Vec::new());
        }
        assert_eq!(
            approved.held.lock().map(|held| held.len()).unwrap_or(0),
            MAX
        );
    }
}
