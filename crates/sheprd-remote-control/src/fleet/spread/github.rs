//! One online computer coordinates sealed PR reads. A request neither reads
//! local credentials nor triggers upstream work. The winning reader does that.
use super::{Fleet, plan};
use crate::{
    control::fleet::{
        FleetId, MemberId,
        exchange::{GITHUB_LEVEL, rank},
        removal,
    },
    desktop::{connect, keys::Keys},
};
use serde::{Serialize, de::DeserializeOwned};
use sheprd_github::pull_request::shared::wire::{Exchange, MAX_FRAME, Reply};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Semaphore,
};

pub(crate) const PURPOSE: u8 = 7;
const ACK: &[u8] = b"sheprd-github-v1";
const TIMEOUT: Duration = Duration::from_secs(3);
static INBOUND: Semaphore = Semaphore::const_new(8);
static OUTBOUND: Semaphore = Semaphore::const_new(8);

fn eligible(fleet: &Fleet, id: FleetId, peer: MemberId) -> bool {
    plan(fleet).is_some_and(|p| p.fleet == id && p.peers.contains_key(&peer))
}

fn decide(fleet: &Fleet, id: FleetId, peer: MemberId, ask: Exchange) -> Reply {
    let mut shared = fleet.peers.shared();
    let (bound, board) = &mut shared.github;
    if *bound != Some(id) {
        *board = Default::default();
        *bound = Some(id);
    }
    board.exchange(peer.0, ask, Instant::now(), crate::web::now_ms() as i64)
}

async fn write(io: &mut (impl AsyncWrite + Unpin), value: &impl Serialize) -> Option<()> {
    let bytes = serde_json::to_vec(value).ok()?;
    if bytes.len() > MAX_FRAME {
        return None;
    }
    io.write_u32(bytes.len() as u32).await.ok()?;
    io.write_all(&bytes).await.ok()?;
    io.flush().await.ok()
}

async fn read<T: DeserializeOwned>(io: &mut (impl AsyncRead + Unpin)) -> Option<T> {
    let length = io.read_u32().await.ok()? as usize;
    if length > MAX_FRAME {
        return None;
    }
    let mut bytes = vec![0; length];
    io.read_exact(&mut bytes).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(crate) async fn serve(
    fleet: &Fleet,
    peer: MemberId,
    hash: &[u8; 32],
    io: &mut (impl AsyncRead + AsyncWrite + Unpin),
) {
    let Ok(_permit) = INBOUND.try_acquire() else {
        return;
    };
    let _ = tokio::time::timeout(TIMEOUT, async {
        let id = plan(fleet)?.fleet;
        if !eligible(fleet, id, peer) {
            return None;
        }
        io.write_all(ACK).await.ok()?;
        io.write_all(&removal::prove(fleet.key(), hash))
            .await
            .ok()?;
        io.flush().await.ok()?;
        let request = read(io).await?;
        if !eligible(fleet, id, peer) {
            return None;
        }
        let reply = decide(fleet, id, peer, request);
        write(io, &reply).await
    })
    .await;
}

pub(crate) async fn exchange(fleet: &Arc<Fleet>, request: Exchange) -> Reply {
    let Ok(_permit) = OUTBOUND.try_acquire() else {
        return Reply::Unavailable;
    };
    tokio::time::timeout(TIMEOUT, route(fleet, request))
        .await
        .ok()
        .flatten()
        .unwrap_or(Reply::Unavailable)
}

fn coordinator(
    id: FleetId,
    me: MemberId,
    online: impl Iterator<Item = (MemberId, u8)>,
) -> MemberId {
    let capable = online
        .filter(|(_, level)| *level >= GITHUB_LEVEL)
        .map(|(member, _)| member);
    rank(id, capable.chain([me])).first().copied().unwrap_or(me)
}

async fn route(fleet: &Fleet, request: Exchange) -> Option<Reply> {
    if !request.valid() {
        return None;
    }
    let mut p = plan(fleet)?;
    let me = fleet.me();
    let online = fleet
        .peers
        .everyone(me)
        .into_iter()
        .filter(|(member, _)| p.peers.contains_key(member));
    let peer = coordinator(p.fleet, me, online);
    if peer == me {
        return Some(decide(fleet, p.fleet, me, request));
    }

    let record = p.peers.remove(&peer)?;
    let dir = fleet.state_dir().to_owned();
    let keys = tokio::task::spawn_blocking(move || Keys::load_or_create(&dir))
        .await
        .ok()?
        .ok()?;
    let (_connection, mut tunnel) = connect::open_record(&record, &keys).await.ok()?;
    let mut opening = vec![PURPOSE];
    opening.extend_from_slice(&removal::prove(fleet.key(), &tunnel.hash));
    tunnel.io.write_all(&opening).await.ok()?;
    let mut ack = [0; ACK.len()];
    tunnel.io.read_exact(&mut ack).await.ok()?;
    if ack != ACK {
        return None;
    }
    let mut proof = [0; removal::PROOF_LEN];
    tunnel.io.read_exact(&mut proof).await.ok()?;
    if !eligible(fleet, p.fleet, peer)
        || !fleet.inner().log.as_ref().is_some_and(|log| {
            log.fleet() == p.fleet && removal::proves(log.state(), &peer, &tunnel.hash, &proof)
        })
    {
        return None;
    }
    write(&mut tunnel.io, &request).await?;
    let answer = read(&mut tunnel.io).await?;
    eligible(fleet, p.fleet, peer).then_some(answer)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_github::pull_request::shared::wire::Action;

    #[test]
    fn readers_agree_despite_older_peers_and_replace_a_lost_coordinator() {
        let id = FleetId([8; 32]);
        let sorted = rank(id, (1..=3).map(|i| MemberId([i; 32])));
        let (legacy, first, second) = (sorted[0], sorted[1], sorted[2]);
        let older = (legacy, GITHUB_LEVEL - 1);
        assert_eq!(
            coordinator(id, first, [(second, GITHUB_LEVEL), older].into_iter()),
            first
        );
        assert_eq!(
            coordinator(id, second, [older, (first, GITHUB_LEVEL)].into_iter()),
            first
        );
        assert_eq!(coordinator(id, second, [older].into_iter()), second);
    }

    #[tokio::test]
    async fn cache_protocol_round_trips_and_rejects_oversized_frames_before_reading() {
        let (mut a, mut b) = tokio::io::duplex(4096);
        let request = Exchange {
            ticket: [0; 16],
            account: [1; 32],
            action: Action::Acquire {
                keys: vec![[2; 32]],
                since: 123,
            },
        };
        let local = crate::control::Request::GitHubCache {
            exchange: request.clone(),
        };
        assert_eq!(
            serde_json::from_slice::<crate::control::Request>(&serde_json::to_vec(&local).unwrap())
                .unwrap(),
            local
        );
        write(&mut a, &request).await.unwrap();
        assert_eq!(read::<Exchange>(&mut b).await, Some(request));
        a.write_u32(MAX_FRAME as u32 + 1).await.unwrap();
        assert_eq!(read::<Exchange>(&mut b).await, None);
    }
}
