//! Host-side coordinator connecting live `Hub` chats and trusted `Relays` to
//! `sharing::worker::Owner` and per-share `sharing::gateway::Route` listeners.
//!
//! No route starts on daemon boot; shares are created only after explicit owner
//! confirmation over the private local control socket.

#[cfg(test)]
use crate::sharing::card;
use crate::{
    control::sharing::{
        ShareCard, ShareCreated, ShareHistory, ShareLink, ShareMode, SharePreview, ShareSource,
        ShareSummary,
    },
    control::shortcuts::TextShortcuts,
    hub::{Chat, Event, Hub},
    relay::Relays,
    sharing::{
        Content, Error, GrantId, History, MAX_LIFETIME, Result, ShareId,
        gateway::{Publish, Route},
        link, remote, shortcuts, static_share,
        worker::{Feed, Owner, Snapshot},
    },
    web::now_ms,
};
use secrecy::ExposeSecret;
use sheprd_chat_protocol::{EndpointId, Transcript};
use sheprd_relay::{Endpoint, client, wire::MAX_INVITATION_SECS};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    sync::{broadcast::error::RecvError, oneshot, watch},
    task::JoinHandle,
};

use announce::Source;
pub(crate) use preview::project_preview;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ServiceError {
    #[error("no connected chat in pane {0}")]
    UnknownChat(String),
    #[error("the chat has not received its first transcript yet")]
    NotReady,
    #[error("no trusted HTTPS relay is configured for sharing")]
    NoRelays,
    #[error("no active share matches that identifier")]
    UnknownShare,
    #[error("this relay does not support static session snapshots")]
    StaticUnsupported,
    #[error("too many active static snapshots; delete one before creating another")]
    StaticLimitReached,
    #[error("could not save the snapshot's delete key locally: {0}")]
    StaticSaveFailed(std::io::Error),
    #[error("could not delete {remaining} static snapshot(s) from their relay; retry when online")]
    StaticDeleteFailed { remaining: usize },
    #[error("this conversation has no shareable messages yet")]
    EmptySnapshot,
    #[error("could not attach to the remote chat: {0}")]
    RemoteAttach(String),
    #[error(transparent)]
    Sharing(#[from] Error),
    #[error(transparent)]
    Relay(#[from] client::Error),
}

struct RouteCleanup {
    feed: tokio::task::AbortHandle,
    /// Dropped with the route, however it ends: the announcer then tells the
    /// chat's program and closes a chat attached for the share.
    _announced: oneshot::Sender<()>,
}

impl Drop for RouteCleanup {
    fn drop(&mut self) {
        self.feed.abort();
    }
}

struct LiveShare {
    pane: String,
    history: ShareHistory,
    include_tools: bool,
    created_ms: u64,
    expires_ms: u64,
    grants: Vec<GrantId>,
    relay: String,
    card: ShareCard,
    stop: watch::Sender<bool>,
    feed_task: JoinHandle<()>,
    route_task: JoinHandle<()>,
}

impl LiveShare {
    fn shutdown(self) {
        let _ = self.stop.send(true);
        self.feed_task.abort();
        self.route_task.abort();
    }

    fn summary(&self, share: ShareId, viewers: usize) -> ShareSummary {
        ShareSummary {
            share: share.0,
            pane: self.pane.clone(),
            mode: ShareMode::Live,
            history: self.history,
            include_tools: self.include_tools,
            created_ms: self.created_ms,
            expires_ms: self.expires_ms,
            grants: self.grants.len(),
            relay: self.relay.clone(),
            card: self.card,
            viewers,
        }
    }
}

pub(crate) struct CreateRequest<'a> {
    pub(crate) pane: &'a str,
    pub(crate) endpoint: Option<&'a EndpointId>,
    pub(crate) mode: ShareMode,
    pub(crate) history: ShareHistory,
    pub(crate) include_tools: bool,
    pub(crate) card: ShareCard,
    /// The previewed card to publish, named by its preview.
    pub(crate) card_token: Option<&'a str>,
    pub(crate) lifetime: Duration,
    pub(crate) relay: Option<&'a str>,
    pub(crate) source: Option<&'a ShareSource>,
}

/// What the share's relay said it holds, from its `/v1/info`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Support {
    /// Sealed invitations, for short links.
    pub(crate) invitations: bool,
    /// Link-preview cards.
    pub(crate) cards: bool,
    /// Static snapshot maximum lifetime in seconds (`None` when unsupported).
    pub(crate) static_max_secs: Option<u32>,
}

/// What a guest of a share would see, and the card its link would show.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    pub(crate) mode: ShareMode,
    pub(crate) history: ShareHistory,
    pub(crate) include_tools: bool,
    pub(crate) card: ShareCard,
}

pub(crate) struct Service {
    owner: Owner,
    live: Mutex<BTreeMap<ShareId, LiveShare>>,
    static_shares: Mutex<static_share::StaticStore>,
    approved: approved::Approved,
    /// The owner's text shortcuts, whose titles guests read.
    shortcuts: watch::Receiver<TextShortcuts>,
}

impl Service {
    /// Names the previewed card so creating the share publishes exactly it.
    fn approve(
        &self,
        pane: &str,
        style: ShareCard,
        previewed: Result<(SharePreview, Option<Vec<u8>>)>,
    ) -> std::result::Result<SharePreview, ServiceError> {
        let (mut preview, png) = previewed.map_err(ServiceError::Sharing)?;
        if let (Some(card), Some(png)) = (preview.card.as_mut(), png) {
            match self.approved.keep(pane, style, png) {
                Some(token) => card.token = token,
                // An image that cannot be approved is not offered.
                None => preview.card = None,
            }
        }
        Ok(preview)
    }

    /// Opens the persistent sharing store in `directory` (durably closing any
    /// shares from prior runs) and starts its bounded serial worker. Blocking.
    pub(crate) fn open(directory: &Path) -> Result<Self> {
        let static_shares = static_share::StaticStore::open(directory, now_ms());
        Ok(Self {
            owner: Owner::open(directory)?,
            live: Mutex::new(BTreeMap::new()),
            static_shares: Mutex::new(static_shares),
            approved: approved::Approved::default(),
            shortcuts: watch::channel(TextShortcuts::default()).1,
        })
    }

    /// Names the shortcuts replies suggest by their titles in `shortcuts`.
    pub(crate) fn with_shortcuts(mut self, shortcuts: watch::Receiver<TextShortcuts>) -> Self {
        self.shortcuts = shortcuts;
        self
    }

    fn named(&self, transcript: Transcript) -> Arc<Transcript> {
        shortcuts::named(Arc::new(transcript), &self.shortcuts.borrow())
    }

    /// Non-secret summaries of currently active live and static shares.
    pub(crate) fn list(&self) -> Vec<ShareSummary> {
        let now = now_ms();
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let ended: Vec<ShareId> = live
            .iter()
            .filter(|(_, entry)| entry.expires_ms <= now || entry.route_task.is_finished())
            .map(|(id, _)| *id)
            .collect();
        for id in ended {
            if let Some(entry) = live.remove(&id) {
                entry.shutdown();
            }
        }
        let watching = self.owner.watching();
        let mut summaries: Vec<ShareSummary> = live
            .iter()
            .map(|(id, entry)| entry.summary(*id, watching.get(id).copied().unwrap_or(0)))
            .collect();
        drop(live);
        summaries.extend(
            self.static_shares
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .list(now),
        );
        summaries
    }

    /// Each pane shared now, with how many guests read it, for the daemon's
    /// status.
    pub(crate) fn watching(&self) -> BTreeMap<String, usize> {
        let mut panes = BTreeMap::new();
        for share in self.list() {
            *panes.entry(share.pane).or_insert(0) += share.viewers;
        }
        panes
    }

    /// Exact host-side allowlist projection of `pane`'s current transcript,
    /// without creating any share, grant, or relay connection.
    pub(crate) fn preview(
        &self,
        hub: &Hub,
        pane: &str,
        expected_endpoint: Option<&EndpointId>,
        policy: Policy,
        expires_ms: Option<u64>,
    ) -> std::result::Result<SharePreview, ServiceError> {
        let (endpoint_id, chat) = hub
            .chat_with_endpoint(pane)
            .filter(|(endpoint_id, _)| {
                expected_endpoint.is_none_or(|expected| expected == endpoint_id)
            })
            .ok_or_else(|| ServiceError::UnknownChat(pane.to_owned()))?;
        let _ = endpoint_id;
        let (transcript, cursor) = chat.base();
        if cursor.is_none() {
            return Err(ServiceError::NotReady);
        }
        self.approve(
            pane,
            policy.card,
            project_preview(&self.named(transcript), policy, expires_ms),
        )
    }

    /// Exact host-side allowlist projection for a remote chat reached via
    /// `source`, without creating any share, grant, or relay connection.
    pub(crate) async fn preview_remote(
        &self,
        source: &ShareSource,
        pane: &str,
        policy: Policy,
        expires_ms: Option<u64>,
    ) -> std::result::Result<SharePreview, ServiceError> {
        let (_, chat) = remote::attach(pane, source)
            .await
            .map_err(ServiceError::RemoteAttach)?;
        let (transcript, cursor) = chat.base();
        chat.close();
        if cursor.is_none() {
            return Err(ServiceError::NotReady);
        }
        self.approve(
            pane,
            policy.card,
            project_preview(&self.named(transcript), policy, expires_ms),
        )
    }

    /// Owner-confirmed creation of a share for `pane`, its first revocable
    /// grant, a dedicated relay route, and its copyable v0 HTTPS link.
    pub(crate) async fn create(
        &self,
        hub: &Hub,
        relays: Option<&Relays>,
        request: CreateRequest<'_>,
    ) -> std::result::Result<ShareCreated, ServiceError> {
        let (endpoint_id, chat, remote_chat) = match request.source {
            Some(source) => {
                let (endpoint_id, chat) = remote::attach(request.pane, source)
                    .await
                    .map_err(ServiceError::RemoteAttach)?;
                (endpoint_id, Arc::clone(&chat), Some(chat))
            }
            None => {
                let (endpoint_id, chat) = hub
                    .chat_with_endpoint(request.pane)
                    .filter(|(endpoint_id, _)| {
                        request
                            .endpoint
                            .is_none_or(|expected| expected == endpoint_id)
                    })
                    .ok_or_else(|| ServiceError::UnknownChat(request.pane.to_owned()))?;
                (endpoint_id, chat, None)
            }
        };
        let close_remote = |remote_chat: Option<Arc<Chat>>| {
            if let Some(chat) = remote_chat {
                chat.close();
            }
        };
        let Some(relays) = relays else {
            close_remote(remote_chat);
            return Err(ServiceError::NoRelays);
        };
        let Some(relay) = relays.share_relay(request.relay) else {
            close_remote(remote_chat);
            return Err(ServiceError::NoRelays);
        };
        let token = relays.token_for(&relay);
        let token_bytes = token
            .as_ref()
            .map_or(&[][..], |token| token.expose().as_bytes());
        let approved_card = request
            .card_token
            .filter(|_| request.card != ShareCard::None)
            .and_then(|token| self.approved.take(token, request.pane, request.card));
        if request.mode == ShareMode::Static {
            let (transcript, cursor) = chat.base();
            close_remote(remote_chat);
            if cursor.is_none() {
                return Err(ServiceError::NotReady);
            }
            let (connection, info) = client::reach_share(&relay, relays.pin(&relay)).await?;
            relays.set_static_max(&relay, info.static_share_max_secs);
            let support = Support {
                invitations: info.invitations,
                cards: info.cards,
                static_max_secs: info.static_share_max_secs,
            };
            return self
                .create_static_with(
                    request.pane,
                    &self.named(transcript),
                    &relay,
                    relays.pin(&relay),
                    connection,
                    support,
                    token_bytes,
                    request.include_tools,
                    request.card,
                    approved_card,
                    request.lifetime,
                )
                .await;
        }
        let source = Source {
            chat: Arc::clone(&chat),
            remote: remote_chat.is_some(),
        };
        let (feed, feed_task) = feed_from_chat(endpoint_id, chat, self.shortcuts.clone());
        if feed.borrow().is_none() {
            feed_task.abort();
            close_remote(remote_chat);
            return Err(ServiceError::NotReady);
        }
        let (connection, info) = match client::reach_share(&relay, relays.pin(&relay)).await {
            Ok(reached) => reached,
            Err(error) => {
                feed_task.abort();
                close_remote(remote_chat);
                return Err(ServiceError::Relay(error));
            }
        };
        relays.set_static_max(&relay, info.static_share_max_secs);
        self.create_with_chat(
            request.pane,
            feed,
            feed_task,
            Some(source),
            &relay,
            connection,
            Support {
                invitations: info.invitations,
                cards: info.cards,
                static_max_secs: info.static_share_max_secs,
            },
            token_bytes,
            Policy {
                mode: ShareMode::Live,
                history: request.history,
                include_tools: request.include_tools,
                card: request.card,
            },
            approved_card,
            request.lifetime,
        )
        .await
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn create_static_on(
        &self,
        pane: &str,
        transcript: &Transcript,
        relay: &Endpoint,
        connection: quinn::Connection,
        support: Support,
        token: &[u8],
        include_tools: bool,
        card: ShareCard,
        card_png: Option<Vec<u8>>,
        lifetime: Duration,
    ) -> std::result::Result<ShareCreated, ServiceError> {
        self.create_static_with(
            pane,
            transcript,
            relay,
            None,
            connection,
            support,
            token,
            include_tools,
            card,
            card_png,
            lifetime,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_static_with(
        &self,
        pane: &str,
        transcript: &Transcript,
        relay: &Endpoint,
        pin: Option<[u8; 32]>,
        connection: quinn::Connection,
        support: Support,
        token: &[u8],
        include_tools: bool,
        card: ShareCard,
        card_png: Option<Vec<u8>>,
        lifetime: Duration,
    ) -> std::result::Result<ShareCreated, ServiceError> {
        let Some(max_secs) = support.static_max_secs.filter(|&secs| secs > 0) else {
            connection.close(0u32.into(), b"done");
            return Err(ServiceError::StaticUnsupported);
        };
        let seconds =
            u32::try_from(lifetime.as_secs().clamp(1, u64::from(max_secs))).unwrap_or(max_secs);
        let created_ms = now_ms();
        if !self
            .static_shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .has_capacity(created_ms)
        {
            connection.close(0u32.into(), b"done");
            return Err(ServiceError::StaticLimitReached);
        }
        let expires_ms = created_ms.saturating_add(u64::from(seconds) * 1000);
        let Some(prepared) =
            static_share::prepare(relay, transcript, include_tools, created_ms, expires_ms)?
        else {
            connection.close(0u32.into(), b"done");
            return Err(ServiceError::EmptySnapshot);
        };
        let result = static_share::upload(
            &connection,
            relay,
            token,
            &prepared,
            seconds,
            card_png,
            support.cards,
        )
        .await;
        let (card_id, link) = match result {
            Ok(uploaded) => uploaded,
            Err(error) => {
                connection.close(0u32.into(), b"done");
                return Err(error.into());
            }
        };
        let share = ShareId(uuid::Uuid::new_v4());
        let record = static_share::StaticRecord {
            share,
            pane: pane.to_owned(),
            include_tools,
            created_ms,
            expires_ms,
            relay: relay.to_string(),
            pin,
            card: if card_id.is_some() {
                card
            } else {
                ShareCard::None
            },
            id: prepared.id,
            delete_token: prepared.delete_token,
        };
        let summary = record.summary();
        let inserted = self
            .static_shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(record, created_ms);
        if let Err(error) = inserted {
            // Undo the relay upload so we never return or orphan a snapshot
            // whose delete key failed to persist.
            let _ = client::delete_static(&connection, token, prepared.id, &prepared.delete_token)
                .await;
            connection.close(0u32.into(), b"done");
            return Err(match error {
                static_share::InsertError::LimitReached => ServiceError::StaticLimitReached,
                static_share::InsertError::Io(io) => ServiceError::StaticSaveFailed(io),
            });
        }
        connection.close(0u32.into(), b"done");
        Ok(ShareCreated {
            share: summary,
            grant: share.0,
            link: ShareLink::new(link.expose_secret().to_owned()),
        })
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn create_on(
        &self,
        pane: &str,
        feed: Feed,
        feed_task: JoinHandle<()>,
        relay: &Endpoint,
        connection: quinn::Connection,
        support: Support,
        token: &[u8],
        policy: Policy,
        card_png: Option<Vec<u8>>,
        lifetime: Duration,
    ) -> std::result::Result<ShareCreated, ServiceError> {
        self.create_with_chat(
            pane, feed, feed_task, None, relay, connection, support, token, policy, card_png,
            lifetime,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_with_chat(
        &self,
        pane: &str,
        feed: Feed,
        feed_task: JoinHandle<()>,
        source: Option<Source>,
        relay: &Endpoint,
        connection: quinn::Connection,
        support: Support,
        token: &[u8],
        policy: Policy,
        card_png: Option<Vec<u8>>,
        lifetime: Duration,
    ) -> std::result::Result<ShareCreated, ServiceError> {
        let Policy {
            mode: _,
            history,
            include_tools,
            card,
        } = policy;
        let close_remote = |source: Option<Source>| {
            if let Some(source) = source {
                source.close();
            }
        };
        let lifetime = lifetime.min(MAX_LIFETIME);
        let share_history = to_history(history);
        let content = Content {
            tools: include_tools,
        };
        let created_ms = now_ms();
        let share = match self
            .owner
            .create(feed, share_history, content, lifetime)
            .await
        {
            Ok(id) => id,
            Err(error) => {
                feed_task.abort();
                close_remote(source);
                return Err(ServiceError::Sharing(error));
            }
        };
        let invite = match self.owner.invite(share).await {
            Ok(invite) => invite,
            Err(error) => {
                let _ = self.owner.stop(share).await;
                feed_task.abort();
                close_remote(source);
                return Err(ServiceError::Sharing(error));
            }
        };
        let route = match Route::new() {
            Ok(route) => Arc::new(route),
            Err(error) => {
                let _ = self.owner.stop(share).await;
                feed_task.abort();
                close_remote(source);
                return Err(ServiceError::Sharing(error));
            }
        };
        // A relay that holds invitations gets a short link; the long link
        // stays the fallback when sealing or publishing fails.
        let sealed = support
            .invitations
            .then(|| link::seal(relay, &invite, &route.offer_now(invite.grant)))
            .and_then(|sealed| {
                sealed
                    .inspect_err(|error| tracing::debug!(%error, "shared-session link not sealed"))
                    .ok()
            });
        // A card goes only beside a short link: the exact image the owner
        // approved in the preview, under a fresh public id.
        let drawn = match (&sealed, support.cards, card_png) {
            (Some(_), true, Some(png)) => {
                let mut id = [0; sheprd_relay::wire::INVITATION_ID_LEN];
                getrandom::fill(&mut id).ok().map(|()| (id, png))
            }
            _ => None,
        };
        let publish = Publish {
            seconds: u16::try_from(lifetime.as_secs().clamp(1, u64::from(MAX_INVITATION_SECS)))
                .unwrap_or(MAX_INVITATION_SECS),
            invitation: sealed
                .as_ref()
                .map(|sealed| (sealed.id, sealed.sealed.clone())),
            card: drawn,
        };
        let card_id = publish.card.as_ref().map(|(id, _)| *id);
        let (serving, published) = match Arc::clone(&route)
            .listen(connection, token, self.owner.access(share), publish)
            .await
        {
            Ok(serving) => serving,
            Err(error) => {
                let _ = self.owner.stop(share).await;
                feed_task.abort();
                close_remote(source);
                return Err(ServiceError::Sharing(error));
            }
        };
        let (stop, stopped) = watch::channel(false);
        let (announced, ended) = oneshot::channel();
        let route_cleanup = RouteCleanup {
            feed: feed_task.abort_handle(),
            _announced: announced,
        };
        if let Some(source) = source {
            tokio::spawn(source.announce(share.0, include_tools, ended));
        }
        let route_task = tokio::spawn(async move {
            let _cleanup = route_cleanup;
            tokio::select! {
                result = serving.run(stopped) => {
                    if let Err(error) = result {
                        tracing::debug!(%error, "shared-session relay route ended");
                    }
                }
                _ = tokio::time::sleep(lifetime) => {
                    tracing::debug!("shared-session relay route expired");
                }
            }
        });
        let offer = match route.offer(invite.grant).await {
            Ok(offer) => offer,
            Err(error) => {
                let _ = stop.send(true);
                route_task.abort();
                feed_task.abort();
                let _ = self.owner.stop(share).await;
                return Err(ServiceError::Sharing(error));
            }
        };
        let card_id = card_id.filter(|_| published.card);
        let encoded = match sealed.filter(|_| published.invitation) {
            Some(sealed) => Ok(sealed.link(relay, card_id.as_ref())),
            None => link::encode(relay, &invite, &offer, support.invitations),
        };
        let encoded = match encoded {
            Ok(link) => link,
            Err(error) => {
                let _ = stop.send(true);
                route_task.abort();
                feed_task.abort();
                let _ = self.owner.stop(share).await;
                return Err(ServiceError::Sharing(error));
            }
        };
        let entry = LiveShare {
            pane: pane.to_owned(),
            history,
            include_tools,
            created_ms,
            expires_ms: invite.expires_ms,
            grants: vec![invite.grant],
            relay: relay.to_string(),
            card: if card_id.is_some() {
                card
            } else {
                ShareCard::None
            },
            stop,
            feed_task,
            route_task,
        };
        let summary = entry.summary(share, 0);
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(share, entry);
        Ok(ShareCreated {
            share: summary,
            grant: invite.grant.0,
            link: ShareLink::new(encoded.expose_secret().to_owned()),
        })
    }

    /// Revokes one grant on a live `share`, stops the whole live share when
    /// `grant` is `None`, or deletes a static snapshot from its relay early.
    pub(crate) async fn revoke(
        &self,
        relays: Option<&Relays>,
        share: ShareId,
        grant: Option<GrantId>,
    ) -> std::result::Result<(), ServiceError> {
        let static_record = self
            .static_shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(share);
        if let Some(record) = static_record {
            if record.expires_ms <= now_ms() {
                self.static_shares
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(share);
                return Ok(());
            }
            static_share::delete_from_relay(relays, &record).await?;
            self.static_shares
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(share);
            return Ok(());
        }
        let stop_whole = match grant {
            None => true,
            Some(grant) => {
                self.owner.revoke(share, grant).await.map_err(|error| {
                    if matches!(error, Error::Denied) {
                        ServiceError::UnknownShare
                    } else {
                        ServiceError::Sharing(error)
                    }
                })?;
                let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(entry) = live.get_mut(&share) {
                    entry.grants.retain(|id| *id != grant);
                    entry.grants.is_empty()
                } else {
                    false
                }
            }
        };
        if stop_whole {
            self.owner.stop(share).await.map_err(|error| {
                if matches!(error, Error::Denied) {
                    ServiceError::UnknownShare
                } else {
                    ServiceError::Sharing(error)
                }
            })?;
            let removed = self
                .live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&share);
            if let Some(entry) = removed {
                entry.shutdown();
            }
        }
        Ok(())
    }

    /// Owner kill switch: stops every live share, closes all guest streams,
    /// and deletes tracked static snapshots from their relays. Each snapshot's
    /// saved delete token stays persisted until its relay confirms deletion (or
    /// the snapshot expires), and any unconfirmed deletion returns an error.
    pub(crate) async fn stop_all(
        &self,
        relays: Option<&Relays>,
    ) -> std::result::Result<(), ServiceError> {
        let live_result = self.owner.stop_all().await;
        self.shutdown_routes();
        let records = self
            .static_shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .snapshot_all();
        let now = now_ms();
        let mut remaining = 0usize;
        for record in records {
            if record.expires_ms <= now
                || static_share::delete_from_relay(relays, &record)
                    .await
                    .is_ok()
            {
                self.static_shares
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(record.share);
            } else {
                remaining += 1;
            }
        }
        live_result?;
        if remaining > 0 {
            return Err(ServiceError::StaticDeleteFailed { remaining });
        }
        Ok(())
    }

    pub(crate) fn shutdown_routes(&self) {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, entry) in std::mem::take(&mut *live) {
            entry.shutdown();
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.shutdown_routes();
    }
}

fn to_history(history: ShareHistory) -> History {
    match history {
        ShareHistory::All => History::All,
        ShareHistory::FromNow => History::FromNow,
    }
}

/// Bridges a live `Hub` chat into the coalesced `watch::Receiver<Option<Snapshot>>`
/// expected by `sharing::worker::Owner`.
fn feed_from_chat(
    endpoint: EndpointId,
    chat: Arc<Chat>,
    shortcuts: watch::Receiver<TextShortcuts>,
) -> (Feed, JoinHandle<()>) {
    let snapshot = move |cursor, transcript| Snapshot {
        endpoint: endpoint.clone(),
        cursor,
        transcript: shortcuts::named(transcript, &shortcuts.borrow()),
    };
    let (view, mut events) = chat.subscribe();
    let (mut current, mut current_cursor) = chat.base();
    let initial = current_cursor
        .filter(|_| view.connected && !chat.is_closed())
        .map(|cursor| snapshot(cursor, Arc::new(current.clone())));
    let (tx, rx) = watch::channel(initial);
    let handle = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(Event::Reset { transcript, cursor }) => {
                    current = (*transcript).clone();
                    current_cursor = Some(cursor);
                    let _ = tx.send(Some(snapshot(cursor, transcript)));
                }
                Ok(Event::Change { change, cursor }) => {
                    if let Some(prev) = current_cursor
                        && prev.epoch == cursor.epoch
                        && cursor.seq <= prev.seq
                    {
                        continue;
                    }
                    let applied = current_cursor.is_some_and(|prev| prev.epoch == cursor.epoch)
                        && current.apply(&change).is_ok();
                    if applied {
                        current_cursor = Some(cursor);
                    } else {
                        let (base, base_cursor) = chat.base();
                        current = base;
                        current_cursor = base_cursor;
                    }
                    if let Some(cursor) = current_cursor {
                        let _ = tx.send(Some(snapshot(cursor, Arc::new(current.clone()))));
                    }
                }
                Ok(Event::Connection) => {
                    if chat.is_closed() {
                        let _ = tx.send(None);
                        break;
                    }
                }
                // The right pane is never shared.
                Ok(Event::Summary | Event::Rail) => {}
                Err(RecvError::Lagged(_)) => {
                    let (base, base_cursor) = chat.base();
                    current = base;
                    current_cursor = base_cursor;
                    let snap =
                        current_cursor.map(|cursor| snapshot(cursor, Arc::new(current.clone())));
                    let _ = tx.send(snap);
                }
                Err(RecvError::Closed) => {
                    let _ = tx.send(None);
                    break;
                }
            }
        }
    });
    (rx, handle)
}

mod announce;
mod approved;
mod preview;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
