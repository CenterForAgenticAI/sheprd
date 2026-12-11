//! Secrets that `sheprd modal secret` asks for in a chat, offered to paired
//! phones through the remote control daemon while their card is open. The
//! card and the phones race fairly: the daemon says who was first, and
//! tells the chat itself when a phone was.

use super::{InteractionStore, Payload, vault};
use crate::{SheprdWindow, remote::supervisor::Supervisor};
use gpui::{Context, Entity};
use sheprd_chat_protocol::EndpointId;
use sheprd_remote_control::control::vault::CommandRequest;

/// What a click on the card's button answers.
pub(super) struct SecretAnswer {
    pub(super) item_id: String,
    pub(super) key: String,
    pub(super) dest: String,
    pub(super) pane: Option<String>,
    pub(super) workspace_root: Option<std::path::PathBuf>,
}

impl InteractionStore {
    /// Lets phones answer the secret card `id`, asked by the chat at
    /// `endpoint`.
    pub(crate) fn offer_secret(&mut self, id: &str, endpoint: EndpointId) {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        if let Payload::Secret { key, dest, .. } = &item.parsed.payload {
            item.offered = Some(CommandRequest {
                id: format!("cmd-{}", uuid::Uuid::new_v4().simple()),
                endpoint,
                key: key.clone(),
                dest: dest.clone(),
                title: item.parsed.title.clone(),
                reason: item.parsed.body.clone(),
            });
        }
    }

    /// The requests phones may answer now.
    pub(crate) fn offered_secrets(&self) -> Vec<CommandRequest> {
        self.items
            .iter()
            .filter_map(|item| item.offered.clone())
            .collect()
    }

    /// A phone answered `request`, whose receipt is `summary`. Whether a
    /// card was still open for it.
    pub(crate) fn answered_by_phone(&mut self, request: &str, summary: String) -> bool {
        let item = self.items.iter_mut().find(|item| {
            item.offered
                .as_ref()
                .is_some_and(|offered| offered.id == request)
        });
        let Some(item) = item else {
            return false;
        };
        item.offered = None;
        item.feedback = Some(summary);
        true
    }

    /// Stops offering the card `id`, which is being answered here.
    fn withdraw(&mut self, id: &str) -> Option<CommandRequest> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        item.offered.take()
    }

    /// Offers `request` again, as it was not answered here after all.
    fn offer_again(&mut self, id: &str, request: Option<CommandRequest>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.offered = request;
        }
    }
}

impl SheprdWindow {
    /// Writes `raw` where the card asks, unless a phone already answered.
    pub(super) fn answer_secret(
        &mut self,
        store: Entity<InteractionStore>,
        answer: SecretAnswer,
        raw: String,
        cx: &mut Context<Self>,
    ) {
        let SecretAnswer {
            item_id,
            key,
            dest,
            pane,
            workspace_root,
        } = answer;
        let root = workspace_root.or_else(|| {
            pane.as_deref()
                .and_then(|pane| self.workspace_path_for_pane(pane))
        });
        let offered = store.update(cx, |s, cx| {
            s.set_feedback(&item_id, format!("Writing {key}…"));
            cx.notify();
            s.withdraw(&item_id)
        });
        let taken = offered
            .as_ref()
            .map(|request| Supervisor::take_secret(cx, &request.id));
        cx.spawn(async move |this, cx| {
            if let Some(taken) = taken
                && let Some(summary) = taken.await
            {
                cx.update(|cx| {
                    store.update(cx, |s, cx| {
                        s.set_feedback(&item_id, summary);
                        cx.notify();
                    });
                });
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    let secret = vault::SecretValue::new(raw)?;
                    let destination = vault::parse_destination(&dest)?;
                    vault::inject(root.as_deref(), &key, &destination, &secret)
                })
                .await;
            cx.update(|cx| {
                let (feedback, again) = match result {
                    Ok(receipt) => {
                        if let Some(pane) = pane.as_deref() {
                            let _ = this.update(cx, |window, cx| {
                                window.send_interaction_reply(pane, &receipt.summary, cx);
                            });
                        }
                        (receipt.summary, None)
                    }
                    Err(error) => (error.to_string(), offered),
                };
                store.update(cx, |s, cx| {
                    s.set_feedback(&item_id, feedback);
                    s.offer_again(&item_id, again);
                    cx.notify();
                });
            });
        })
        .detach();
    }
}
