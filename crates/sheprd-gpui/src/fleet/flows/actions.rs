//! Membership and host actions for Sheprd machines reached over SSH:
//! inviting a computer (explicitly or automatically once approved), sharing
//! a Sheprd host, and scrubbing a machine's fleet access.

use super::{daemon, hand_over_with};
use crate::{
    fleet::{Error, Fleet, Link, Machine, plain, remote},
    remote::Supervisor,
};
use gpui::{App, BackgroundExecutor};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::fleet::{
    Bundle, HostId, HostIntro, Method, View,
    sync::{self, Ask},
};
use std::sync::atomic::AtomicBool;

/// What a Sheprd machine in no fleet (`Error::NotInFleet`) should do when
/// automatic merging is considered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum InviteCheck {
    /// Eligible to request an automatic bundle and invite as a member.
    Invite,
    /// Previously proven host id or a known SSH host key matches a host or
    /// member removed from this fleet: never auto-re-invite it.
    Removed(String),
    /// Leave it uninvited for now (not auto-merging, not a live member,
    /// unchecked or non-SSH target, or already live in the fleet).
    Skip,
}

/// Decides whether a Sheprd machine in no fleet (`Error::NotInFleet`) should be
/// automatically invited as a member of `view`'s fleet.
///
/// Matches both any previously proven host id (`was`) and the target's known
/// SSH host keys (`known`) against `removed` (which holds both removed hosts
/// and tombstoned members' CA / plain SSH host key ids), so a removed member
/// that withholds its CA proof cannot be auto-re-invited.
pub(crate) fn should_auto_invite(
    view: &View,
    auto_merge: bool,
    target: &ConnectTarget,
    was: Option<&str>,
    known: &[String],
    removed: &[String],
) -> InviteCheck {
    if let Some(host) = was.filter(|host| removed.iter().any(|gone| gone == host)) {
        return InviteCheck::Removed(host.to_owned());
    }
    if let Some(host) = known.iter().find_map(|key| {
        let id = HostId::plain(key).to_string();
        removed.iter().any(|gone| gone == &id).then_some(id)
    }) {
        return InviteCheck::Removed(host);
    }
    if !auto_merge || !view.members.iter().any(|member| member.id == view.me) {
        return InviteCheck::Skip;
    }
    let Ok(ssh_target) = plain::strict_target(target) else {
        return InviteCheck::Skip;
    };
    let already_live = view
        .hosts
        .iter()
        .any(|host| host.target.as_deref() == Some(ssh_target.as_str()))
        || known.iter().any(|key| {
            let id = HostId::plain(key).to_string();
            view.hosts.iter().any(|host| host.id == id)
        });
    if already_live {
        return InviteCheck::Skip;
    }
    InviteCheck::Invite
}

/// If `bundle`'s host carries a CA host id or SSH host key matching `removed`,
/// returns that removed host id. Used to prevent an automatic invite from
/// re-admitting a removed host or member that withheld its probe proof.
pub(crate) fn bundle_removed_host(bundle: Option<&Bundle>, removed: &[String]) -> Option<String> {
    let host = bundle?.host.as_ref()?;
    if let Ok(id) = host.id() {
        let id = id.to_string();
        if removed.iter().any(|gone| gone == &id) {
            return Some(id);
        }
    }
    host.record.ssh_host_keys.iter().find_map(|key| {
        let id = HostId::plain(key).to_string();
        removed.iter().any(|gone| gone == &id).then_some(id)
    })
}

pub(super) enum InviteOutcome {
    Invited {
        peer: Option<String>,
        theirs: Vec<String>,
        ours: Vec<String>,
    },
    Removed(String),
}

/// Invites the computer `machine` to join: it signs its own bundle for the
/// fleet, this computer's daemon admits it (a person here asked for it),
/// and the whole log is handed over, which the machine takes only because
/// it admits it.
pub(crate) fn invite(
    cx: &mut App,
    id: String,
    machine: Machine,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    invite_all(cx, vec![(id, machine)], done);
}

/// Invites each of `machines` in turn, as [`invite`] does one, which a
/// person here approved as one change. A failure does not stop the others;
/// `done` gets the first, naming its machine when there were several.
pub(crate) fn invite_all(
    cx: &mut App,
    machines: Vec<(String, Machine)>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    let (Some(client), Some(fleet)) = (
        Supervisor::client(cx),
        Fleet::view(cx).map(|view| view.fleet.clone()),
    ) else {
        done(Some(Error::NoDaemon.to_string()), cx);
        return;
    };
    // One fleet change at a time: a join under way would leave this
    // computer in no fleet to invite anyone into.
    if Fleet::busy(cx) {
        done(Some(Error::Busy.to_string()), cx);
        return;
    }
    for (id, _) in &machines {
        Fleet::set_acting(cx, id, true);
    }
    let executor = cx.background_executor().clone();
    let several = machines.len() > 1;
    cx.spawn(async move |cx| {
        let mut failure = None;
        for (id, machine) in machines {
            let outcome = invite_one(&client, &executor, &machine, &fleet, false, &[]).await;
            if let Err(error) = &outcome {
                tracing::debug!(%error, "Could not invite a computer to the fleet");
                failure.get_or_insert_with(|| {
                    if several {
                        format!("{}: {error}", machine.label)
                    } else {
                        error.to_string()
                    }
                });
            }
            cx.update(|cx| {
                Fleet::set_acting(cx, &id, false);
                // It is in the fleet now, whatever it said before: sync it.
                if outcome.is_ok() {
                    Fleet::set_link(cx, &id, Link::restart);
                }
            });
        }
        cx.update(|cx| {
            Fleet::refresh(cx);
            done(failure, cx);
        });
    })
    .detach();
}

pub(super) async fn invite_one(
    client: &crate::remote::supervisor::Client,
    executor: &BackgroundExecutor,
    machine: &Machine,
    fleet: &str,
    auto: bool,
    removed: &[String],
) -> Result<InviteOutcome, Error> {
    let target = machine.target.clone();
    let named = fleet.to_owned();
    let (bundle, signature, level) = executor
        .spawn(async move { remote::bundle(&target, &named, auto, &AtomicBool::new(false)) })
        .await?;
    let parsed = sync::bytes(&bundle)
        .ok()
        .and_then(|bytes| Bundle::from_bytes(&bytes).ok());
    if auto && let Some(removed_host) = bundle_removed_host(parsed.as_ref(), removed) {
        return Ok(InviteOutcome::Removed(removed_host));
    }
    let peer = parsed
        .as_ref()
        .and_then(|bundle| bundle.host.as_ref()?.id().ok())
        .map(|host| host.to_string());
    daemon(
        client,
        Ask::Admit {
            bundle,
            signature,
            method: Method::Ssh,
            level,
        },
    )
    .await?;
    let (theirs, ours) = hand_over_with(
        client,
        executor,
        &machine.target,
        fleet,
        peer.as_deref(),
        false,
    )
    .await?;
    Ok(InviteOutcome::Invited { peer, theirs, ours })
}

/// Shares the Sheprd host `machine` with the fleet, leaving out the
/// computer members in `deny`: it signs its own record with its
/// certificate authority, this computer's daemon adds it (a person here
/// asked for it), and the whole log is handed over, which the host takes
/// only because it shares it.
pub(crate) fn share(
    cx: &mut App,
    id: String,
    machine: Machine,
    deny: Vec<String>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    let (Some(client), Some(fleet)) = (
        Supervisor::client(cx),
        Fleet::view(cx).map(|view| view.fleet.clone()),
    ) else {
        done(Some(Error::NoDaemon.to_string()), cx);
        return;
    };
    Fleet::set_acting(cx, &id, true);
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let outcome = async {
            let target = machine.target.clone();
            let intro = executor
                .spawn(async move { remote::intro(&target, &AtomicBool::new(false)) })
                .await?;
            let peer = sync::bytes(&intro)
                .ok()
                .and_then(|bytes| HostIntro::from_bytes(&bytes).ok())
                .and_then(|intro| intro.id().ok())
                .map(|host| host.to_string());
            daemon(&client, Ask::AddHost { intro, deny }).await?;
            // The host takes the log because it shares it, then lets in
            // the computers allowed there; syncing keeps it current.
            hand_over_with(
                &client,
                &executor,
                &machine.target,
                &fleet,
                peer.as_deref(),
                true,
            )
            .await?;
            Ok::<_, Error>(())
        }
        .await;
        cx.update(|cx| {
            Fleet::set_acting(cx, &id, false);
            // It is in the fleet now, whatever it said before: sync it.
            if outcome.is_ok() {
                Fleet::set_link(cx, &id, Link::restart);
            }
            Fleet::refresh(cx);
            done(outcome.err().map(|error| error.to_string()), cx);
        });
    })
    .detach();
}

/// Removes every way a fleet reaches `machine`'s account, over SSH: the
/// last resort for a host no member can reach or a fleet that is gone (a
/// person here asked for it). Signs nothing: it only takes access away.
pub(crate) fn scrub(
    cx: &mut App,
    id: String,
    machine: Machine,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    Fleet::set_acting(cx, &id, true);
    let target = machine.target;
    let task = cx
        .background_executor()
        .spawn(async move { remote::scrub(&target, &AtomicBool::new(false)) });
    cx.spawn(async move |cx| {
        let outcome = task.await;
        cx.update(|cx| {
            Fleet::set_acting(cx, &id, false);
            Fleet::set_link(cx, &id, |link| *link = Link::default());
            Fleet::refresh(cx);
            done(outcome.err().map(|error| error.to_string()), cx);
        });
    })
    .detach();
}
