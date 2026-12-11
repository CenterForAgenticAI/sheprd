//! Offers open `sheprd modal secret` cards to paired phones, and closes the
//! ones a phone answers. The daemon forgets an offer that is not renewed,
//! so while any card is open it is sent every second, which is also how an
//! answer is heard of.

use super::*;
use crate::agent_interactions::InteractionStore;
use sheprd_remote_control::control::vault::{Answered, CommandRequest, Offer};

const RENEW: Duration = Duration::from_secs(1);
/// After a failure, as an older daemon refuses each offer.
const RETRY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Secrets {
    sending: bool,
    /// What the daemon last took.
    sent: Vec<CommandRequest>,
    /// When the next offer is due though nothing changed.
    pub(super) due: Option<Instant>,
    failed: bool,
}

impl Supervisor {
    pub(super) fn poll_secrets(cx: &mut App) {
        let requests = InteractionStore::try_global(cx)
            .map(|store| store.read(cx).offered_secrets())
            .unwrap_or_default();
        let supervisor = cx.global_mut::<Self>();
        let secrets = &supervisor.secrets;
        let changed = requests != secrets.sent;
        let waiting = secrets.due.is_some_and(|due| Instant::now() < due);
        if secrets.sending
            || !matches!(supervisor.health, Health::Running(_))
            || (!changed && requests.is_empty())
            || (waiting && (secrets.failed || !changed))
        {
            return;
        }
        let Some(client) = Self::client(cx) else {
            return;
        };
        cx.global_mut::<Self>().secrets.sending = true;
        let answer = client.request(Request::SecretRequests(Offer {
            requests: requests.clone(),
            taking: None,
        }));
        cx.spawn(async move |cx| {
            let answer = answer.await;
            cx.update(|cx| {
                let secrets = &mut cx.global_mut::<Self>().secrets;
                secrets.sending = false;
                let Ok(Response::SecretRequests { answered }) = answer else {
                    secrets.failed = true;
                    secrets.sent.clear();
                    secrets.due = Some(Instant::now() + RETRY);
                    return;
                };
                secrets.failed = false;
                secrets.sent = requests;
                secrets.due = Some(Instant::now() + RENEW);
                Self::close_answered(cx, answered);
            });
        })
        .detach();
    }

    fn close_answered(cx: &mut App, answered: Vec<Answered>) {
        let Some(store) = InteractionStore::try_global(cx).filter(|_| !answered.is_empty()) else {
            return;
        };
        store.update(cx, |store, cx| {
            for Answered { id, summary } in answered {
                store.answered_by_phone(&id, summary);
            }
            cx.notify();
        });
        cx.refresh_windows();
    }

    /// Keeps phones from answering `request`, which is being answered here.
    /// The receipt, when a phone was first. Without a daemon no phone was.
    pub(crate) fn take_secret(cx: &App, request: &str) -> Task<Option<String>> {
        let running = cx
            .try_global::<Self>()
            .is_some_and(|supervisor| matches!(supervisor.health, Health::Running(_)));
        let Some(client) = Self::client(cx).filter(|_| running) else {
            return Task::ready(None);
        };
        let requests = InteractionStore::try_global(cx)
            .map(|store| store.read(cx).offered_secrets())
            .unwrap_or_default();
        let id = request.to_owned();
        let answer = client.request(Request::SecretRequests(Offer {
            requests,
            taking: Some(id.clone()),
        }));
        cx.background_executor().spawn(async move {
            match answer.await {
                Ok(Response::SecretRequests { answered }) => answered
                    .into_iter()
                    .find(|one| one.id == id)
                    .map(|one| one.summary),
                _ => None,
            }
        })
    }
}
