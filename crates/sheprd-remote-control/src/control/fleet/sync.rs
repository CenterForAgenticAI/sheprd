//! What Sheprd asks its daemon about the fleet (`Request::Fleet`), and the
//! exchange `sheprd-remote-control fleet apply` runs over SSH on another
//! member or host. Operations travel as their canonical bytes in
//! base64url, so nothing here can change what was signed.

use super::{
    Body, Error, FleetId, HostId, HostKind, Kind, Log, MemberId, Method, Op, OpId, Reason, Result,
    State,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

pub use super::sync_checkpoint::{
    Checkpoint, DecodedCheckpoint, MAX_CHECKPOINT_ADMISSIONS, MAX_CHECKPOINT_HOST_REMOVALS,
    MAX_CHECKPOINT_LINKS, MAX_CHECKPOINT_ROTATIONS, MAX_LINK_OP_BYTES, admits_with_evidence,
};

/// The most operation bytes one answer carries before saying `more`.
pub const MAX_ANSWER_BYTES: usize = 256 * 1024;
/// Base64url headroom for a single pruned checkpoint snapshot (`op` + `state`
/// + retained admission/link/rotation proofs; stays inside `MAX_FRAME_SIZE`).
const MAX_CHECKPOINT_WIRE_BYTES: usize = super::MAX_STATE / 3 * 4 + 4 * 1024 * 1024;
/// The largest `fleet apply` request or answer read, including a checkpoint
/// snapshot when a peer catches up from a pruned log.
pub const MAX_REQUEST_BYTES: usize = MAX_CHECKPOINT_WIRE_BYTES + 2 * MAX_ANSWER_BYTES + 64 * 1024;
/// The most heads one phone `/api/v2/fleet/sync` request may name.
pub const MAX_HEADS: usize = 64;
/// The most heads one daemon `fleet apply` request or desktop [`Frontier`]
/// may name: matches [`super::MAX_OPS`] so wide forked histories can finish
/// exchanging without hitting a head-list bound, while staying well inside
/// [`MAX_REQUEST_BYTES`].
pub const MAX_APPLY_HEADS: usize = super::MAX_OPS;
/// The most distinct operation ids a [`Frontier`] tracks in one exchange.
pub const MAX_FRONTIER_SEEN: usize = super::saved::MAX_HELD;
/// Most ancestor locators a daemon emits for common-ancestor discovery.
pub const MAX_LOCATORS: usize = 32;
/// Most head/locator ids sent in one `Apply::heads` list, matching the
/// HTTP sync endpoint's `MAX_HEADS` bound.
pub const MAX_SYNC_HEADS: usize = 64;

fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// One `fleet apply`: the caller's heads, so the answer carries what it
/// lacks, and the operations it believes the receiver lacks.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Apply {
    /// The fleet, hex; none from a caller asking a host with no fleet yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet: Option<String>,
    #[serde(default)]
    pub heads: Vec<String>,
    #[serde(default)]
    pub ops: Vec<String>,
    /// Pruned checkpoint snapshot, when the sender's log is pruned past the
    /// receiver's known heads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Box<Checkpoint>>,
    /// A fresh random value the answering computer signs with its
    /// certificate authority ([`Proof`]), so the caller knows it is a host
    /// the fleet holds before sending it anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    /// The host the machine on the other end proved it is, hex, when Sheprd
    /// asks its own daemon on that machine's behalf: the daemon exports
    /// nothing to a host the fleet no longer holds, checked under the lock
    /// the export is read under, as the host may be removed while its
    /// answer was on its way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
    /// True only when a person explicitly shared this computer as a host
    /// (`flows::share`): lets a previously scrubbed Sheprd host accept the
    /// shared-host handover without making background `fleet intro` reads
    /// clear its scrub guard.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rejoin: bool,
}

/// What `fleet admit` reads on standard input: the joining computer's
/// bundle and its signature over [`super::Bundle::join_message`],
/// base64url, as [`Ask::Admit`] takes them, admitted over SSH.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Admission {
    pub bundle: String,
    pub signature: String,
    /// What the joiner's build said it understands
    /// ([`super::exchange::LEVEL`]): 0 from a build before levels.
    #[serde(default)]
    pub level: u8,
}

/// An answering computer's proof that it is the host its certificate
/// names: its certificate authority's certificate and key, and that key's
/// signature over [`proof_message`], all base64url.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Proof {
    pub certificate: String,
    pub key: String,
    pub signature: String,
}

/// What a `fleet apply` came to.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    pub fleet: String,
    pub heads: Vec<String>,
    /// What the caller lacks, in graph order.
    pub ops: Vec<String>,
    /// How many of the caller's operations were refused.
    #[serde(default)]
    pub refused: usize,
    /// Subset of [`Self::refused`] whose signatures verified and that were
    /// refused solely by log capacity bounds (`Error::Full`), so callers on
    /// a full log can still paginate past them to receive later removals.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub full: usize,
    /// Why the caller's operations were refused: each distinct rule that
    /// failed (`Error`'s message), for a phone to show. Never content.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    /// The answer stopped at [`MAX_ANSWER_BYTES`]: ask again.
    #[serde(default)]
    pub more: bool,
    /// The answering computer's proof, when the caller sent a nonce and it
    /// has a certificate authority to sign with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Proof>,
    /// Current heads plus exponentially spaced ancestors, hex, for sync
    /// negotiation with divergent peers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locators: Vec<String>,
    /// Pruned checkpoint snapshot, sent when this log is pruned to a
    /// checkpoint and the caller named no operation held here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Box<Checkpoint>>,
}

/// What a computer answering a `fleet apply` signs: the domain, the
/// caller's nonce, then its fleet and its heads, each after its length.
#[must_use]
pub fn proof_message(nonce: &str, fleet: &str, heads: &[String]) -> Vec<u8> {
    let mut message = [super::DOMAIN, b"/sync"].concat();
    for text in std::iter::once(nonce)
        .chain(std::iter::once(fleet))
        .chain(heads.iter().map(String::as_str))
    {
        message.extend_from_slice(&u32::try_from(text.len()).unwrap_or(u32::MAX).to_be_bytes());
        message.extend_from_slice(text.as_bytes());
    }
    message
}

/// Whether `applied` comes from one of `hosts` (host ids, hex): its proof's
/// certificate hashes to one of them, holds the proof's key, and that key
/// signed [`proof_message`] for `nonce`, this answer's fleet, and its
/// heads. A machine that only echoes a fleet id proves nothing.
#[must_use]
pub fn proven(applied: &Applied, nonce: &str, hosts: &[String]) -> bool {
    proven_host(applied, nonce, hosts).is_some()
}

/// Which of `hosts` proved `applied`, as [`proven`] checks it.
#[must_use]
pub fn proven_host(applied: &Applied, nonce: &str, hosts: &[String]) -> Option<String> {
    use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
    let proof = applied.proof.as_ref()?;
    let (Ok(certificate), Ok(key), Ok(signature)) = (
        bytes(&proof.certificate),
        bytes(&proof.key),
        bytes(&proof.signature),
    ) else {
        return None;
    };
    let host = HostId(super::sha256(&[&certificate])).to_string();
    // As `host_relay` checks a carried answer: the key must be the
    // certificate's own.
    if !hosts.contains(&host)
        || key.len() != 65
        || key[0] != 0x04
        || !certificate
            .windows(key.len())
            .any(|window| window == key.as_slice())
    {
        return None;
    }
    let (Ok(key), Ok(signature)) = (
        VerifyingKey::from_sec1_bytes(&key),
        Signature::from_slice(&signature),
    ) else {
        return None;
    };
    let message = proof_message(nonce, &applied.fleet, &applied.heads);
    key.verify(&message, &signature).is_ok().then_some(host)
}

impl Apply {
    /// The heads, read; too many or one that is not an id fails the request.
    pub fn heads(&self) -> Result<Vec<OpId>> {
        if self.heads.len() > MAX_APPLY_HEADS {
            return Err(Error::Bounds);
        }
        self.heads
            .iter()
            .map(|head| OpId::from_hex(head).ok_or(Error::Encoding))
            .collect()
    }

    /// The operations, read.
    pub fn ops(&self) -> Result<Vec<Op>> {
        decode_ops(&self.ops)
    }

    /// The checkpoint snapshot, read when present.
    pub fn checkpoint(&self) -> Result<Option<(Op, Vec<u8>)>> {
        self.checkpoint
            .as_deref()
            .map(Checkpoint::decode)
            .transpose()
    }

    /// The checkpoint snapshot and any retained proofs, read when present.
    pub fn checkpoint_with_admissions(&self) -> Result<Option<DecodedCheckpoint>> {
        self.checkpoint
            .as_deref()
            .map(Checkpoint::decode_full)
            .transpose()
    }
}

/// The answer to `apply` from `log`: its heads and what the caller lacks.
#[must_use]
pub fn answer(log: &Log, caller_heads: &[OpId], refused: usize) -> Applied {
    let mut ops = Vec::new();
    let mut bytes = 0usize;
    let mut more = false;
    let checkpoint = if log.needs_checkpoint_for(caller_heads) {
        if let Ok(Some((cp, raw_bytes))) = Checkpoint::encode_from_log(log) {
            bytes = bytes.saturating_add(raw_bytes);
            Some(Box::new(cp))
        } else {
            None
        }
    } else {
        None
    };
    for op in log.missing_for(caller_heads) {
        let encoded = op.encode();
        if bytes + encoded.len() > MAX_ANSWER_BYTES {
            more = true;
            break;
        }
        bytes += encoded.len();
        ops.push(URL_SAFE_NO_PAD.encode(encoded));
    }
    Applied {
        fleet: log.fleet().to_string(),
        heads: log.heads().iter().map(ToString::to_string).collect(),
        ops,
        refused,
        full: 0,
        reasons: Vec::new(),
        more,
        proof: None,
        locators: log
            .sync_locators(MAX_LOCATORS)
            .iter()
            .map(ToString::to_string)
            .collect(),
        checkpoint,
    }
}

/// Tracks the frontier (sink operations) of pages already exchanged during a
/// multi-part sync.
///
/// When two peers hold >[`MAX_ANSWER_BYTES`] logs with divergent heads and a
/// page contains only operations the receiver already had, the receiver's own
/// heads do not move. Passing this frontier alongside `heads` and `locators`
/// in the next [`Apply::heads`] ensures the sender's `missing_for` marks every
/// operation already sent in earlier pages as known, guaranteeing forward
/// progress even against older daemons that do not emit `locators`.
#[derive(Clone, Debug, Default)]
pub struct PageFrontier {
    tips: Vec<OpId>,
}

impl PageFrontier {
    /// Records the operations in one exchanged page ([`Applied::ops`]),
    /// advancing the frontier to the sinks of all pages seen so far.
    pub fn record_encoded(&mut self, encoded_ops: &[String]) {
        let ops: Vec<Op> = encoded_ops
            .iter()
            .filter_map(|text| {
                let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
                Op::decode(&bytes).ok()
            })
            .collect();
        self.record_ops(&ops);
    }

    /// Records a checkpoint snapshot's root id into the page frontier so the
    /// next request's `heads` includes it.
    pub fn record_checkpoint(&mut self, checkpoint: Option<&Checkpoint>) {
        if let Some(id) = Frontier::summarize_checkpoint(checkpoint)
            && !self.tips.contains(&id)
        {
            self.tips.push(id);
            if self.tips.len() > MAX_LOCATORS {
                let drop = self.tips.len() - MAX_LOCATORS;
                self.tips.drain(..drop);
            }
        }
    }

    /// Records decoded operations from one exchanged page.
    pub fn record_ops(&mut self, ops: &[Op]) {
        if ops.is_empty() {
            return;
        }
        let mut referenced = std::collections::HashSet::new();
        let mut page_ids = std::collections::HashSet::with_capacity(ops.len());
        for op in ops {
            page_ids.insert(op.id());
            for &parent in op.parents() {
                referenced.insert(parent);
            }
        }
        self.tips
            .retain(|tip| !referenced.contains(tip) && !page_ids.contains(tip));
        for op in ops {
            let id = op.id();
            if !referenced.contains(&id) && !self.tips.contains(&id) {
                self.tips.push(id);
            }
        }
        if self.tips.len() > MAX_LOCATORS {
            let drop = self.tips.len() - MAX_LOCATORS;
            self.tips.drain(..drop);
        }
    }

    /// Builds the [`Apply::heads`] list for the next sync request: `heads`
    /// first, then the recorded page frontier (newest first so recent pages
    /// are never truncated), then `locators`, deduplicated and capped at
    /// [`MAX_SYNC_HEADS`].
    #[must_use]
    pub fn heads(&self, heads: &[String], locators: &[String]) -> Vec<String> {
        let mut out = Vec::with_capacity(
            (heads.len() + self.tips.len() + locators.len()).min(MAX_SYNC_HEADS),
        );
        let mut seen = std::collections::HashSet::new();
        let mut push = |id: String| {
            if out.len() < MAX_SYNC_HEADS && seen.insert(id.clone()) {
                out.push(id);
            }
        };
        for head in heads {
            push(head.clone());
        }
        for tip in self.tips.iter().rev() {
            push(tip.to_string());
        }
        for locator in locators {
            push(locator.clone());
        }
        out
    }
}

impl Applied {
    /// Records how many of [`Self::refused`] were signature-verified capacity
    /// refusals (`Error::Full`).
    #[must_use]
    pub fn with_full(mut self, full: usize) -> Self {
        self.full = full.min(self.refused);
        self
    }

    /// Refused operations that were NOT signature-verified capacity refusals.
    #[must_use]
    pub fn unverified_refused(&self) -> usize {
        self.refused.saturating_sub(self.full)
    }
}

/// Bounds a head list to [`MAX_APPLY_HEADS`] so callers never exceed the
/// request limit even on wide forked histories.
#[must_use]
pub fn bound_heads(heads: &[String]) -> Vec<String> {
    heads.iter().take(MAX_APPLY_HEADS).cloned().collect()
}

/// Operations from base64url text.
pub fn decode_ops(ops: &[String]) -> Result<Vec<Op>> {
    ops.iter()
        .map(|text| {
            let bytes = URL_SAFE_NO_PAD.decode(text).map_err(|_| Error::Encoding)?;
            Op::decode(&bytes)
        })
        .collect()
}

/// Operations as base64url text.
#[must_use]
pub fn encode_ops<'a>(ops: impl IntoIterator<Item = &'a Op>) -> Vec<String> {
    ops.into_iter()
        .map(|op| URL_SAFE_NO_PAD.encode(op.encode()))
        .collect()
}

/// Decoded `(op_id, parents)` pairs from one page of operations, used to
/// advance a [`Frontier`] only after the daemon has verified the page.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PageSummary {
    ops: Vec<(OpId, Vec<OpId>)>,
}

/// Tracks the minimal DAG frontier of verified operations seen during a
/// paginated `fleet apply` exchange so [`Log::missing_for`] advances past
/// each chunk even when peers have diverged beyond [`MAX_ANSWER_BYTES`].
///
/// Bounded to at most [`MAX_APPLY_HEADS`] heads and [`MAX_FRONTIER_SEEN`]
/// seen ids so wide accepted histories still converge while a hostile peer
/// cannot grow the request or memory without limit.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Frontier {
    heads: std::collections::BTreeSet<OpId>,
    seen: std::collections::BTreeSet<OpId>,
}

impl Frontier {
    /// Starts a frontier from hex head ids (at most [`MAX_APPLY_HEADS`]).
    #[must_use]
    pub fn from_hex(heads: &[String]) -> Self {
        let mut frontier = Self::default();
        frontier.merge_hex(heads);
        frontier
    }

    /// Extracts `(id, parents)` from one base64url-encoded page before the
    /// page is moved into a daemon `Apply` request, so the caller can advance
    /// the frontier only after verification succeeds.
    #[must_use]
    pub fn summarize(ops: &[String]) -> PageSummary {
        let mut summary = Vec::with_capacity(ops.len());
        for text in ops {
            let Ok(bytes) = URL_SAFE_NO_PAD.decode(text) else {
                continue;
            };
            let Ok(op) = Op::decode(&bytes) else {
                continue;
            };
            summary.push((op.id(), op.parents().to_vec()));
        }
        PageSummary { ops: summary }
    }

    /// Extracts the checkpoint operation id before the checkpoint is moved
    /// into a daemon `Apply` request.
    #[must_use]
    pub fn summarize_checkpoint(checkpoint: Option<&Checkpoint>) -> Option<OpId> {
        let checkpoint = checkpoint?;
        let bytes = URL_SAFE_NO_PAD.decode(&checkpoint.op).ok()?;
        let op = Op::decode(&bytes).ok()?;
        Some(op.id())
    }

    /// Records a verified checkpoint root id in the frontier, returning `true`
    /// when it was not already seen in this exchange.
    pub fn advance_checkpoint(&mut self, id: OpId) -> bool {
        if self.seen.contains(&id) || self.seen.len() >= MAX_FRONTIER_SEEN {
            return false;
        }
        self.seen.insert(id);
        self.heads.insert(id);
        self.trim_heads();
        true
    }

    /// Adds hex head ids that have not already been observed and superseded
    /// in an earlier chunk, respecting [`MAX_APPLY_HEADS`].
    pub fn merge_hex(&mut self, heads: &[String]) {
        for head in heads {
            if self.heads.len() >= MAX_APPLY_HEADS {
                break;
            }
            if let Some(id) = OpId::from_hex(head)
                && !self.seen.contains(&id)
            {
                self.heads.insert(id);
            }
        }
    }

    /// Folds one base64url-encoded page of operations (in graph order) into
    /// the frontier, replacing each operation's parents with its own id.
    ///
    /// Returns `true` if `ops` contained at least one operation not already
    /// seen in this exchange (within [`MAX_FRONTIER_SEEN`]), so callers stop
    /// if a peer stalls or repeats a page.
    pub fn advance(&mut self, ops: &[String]) -> bool {
        let summary = Self::summarize(ops);
        self.advance_summary(&summary)
    }

    /// Folds a pre-summarized verified page into the frontier.
    pub fn advance_summary(&mut self, summary: &PageSummary) -> bool {
        let mut progressed = false;
        for (id, parents) in &summary.ops {
            if self.seen.contains(id) {
                continue;
            }
            if self.seen.len() >= MAX_FRONTIER_SEEN {
                break;
            }
            self.seen.insert(*id);
            progressed = true;
            for parent in parents {
                self.heads.remove(parent);
            }
            self.heads.insert(*id);
            self.trim_heads();
        }
        progressed
    }

    /// Current frontier heads, hex-encoded, bounded to [`MAX_APPLY_HEADS`].
    /// Observed heads (from pages already exchanged) come first so pagination
    /// always keeps heads the peer is known to hold.
    #[must_use]
    pub fn heads(&self) -> Vec<String> {
        let observed = self.heads.iter().filter(|id| self.seen.contains(*id));
        let initial = self.heads.iter().filter(|id| !self.seen.contains(*id));
        observed
            .chain(initial)
            .take(MAX_APPLY_HEADS)
            .map(ToString::to_string)
            .collect()
    }

    fn trim_heads(&mut self) {
        while self.heads.len() > MAX_APPLY_HEADS {
            let drop_id = self
                .heads
                .iter()
                .find(|id| !self.seen.contains(*id))
                .or_else(|| self.heads.iter().next())
                .copied();
            let Some(id) = drop_id else {
                break;
            };
            self.heads.remove(&id);
        }
    }
}

/// What Sheprd asks its daemon.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "ask")]
pub enum Ask {
    /// The fleet as this daemon sees it.
    Status,
    /// Founds a fleet with this computer as its only member.
    Found,
    /// This computer's bundle, signed for `fleet`, for a member that is
    /// about to admit it after an explicit user action.
    Bundle { fleet: String },
    /// This computer's bundle, signed for `fleet`, for an automatic
    /// invitation: refuses signing while a saved scrub guard blocks joining
    /// rather than lifting it. A separate variant so older running daemons
    /// reject it instead of treating it as an explicit `Bundle`.
    AutoBundle { fleet: String },
    /// This computer's bundle signed for `fleet` and bound to a Bluetooth
    /// pairing whose token hashes to `pairing`, base64url
    /// (`bluetooth::pairing_digest`), for a claim that joins it.
    Joining { fleet: String, pairing: String },
    /// Admits a member, after a person's approval here.
    Admit {
        bundle: String,
        signature: String,
        method: Method,
        /// What the joiner's build said it understands
        /// ([`super::exchange::LEVEL`]): 0 from a build before levels.
        #[serde(default)]
        level: u8,
    },
    /// Removes a member, and what goes with it.
    Remove {
        member: String,
        #[serde(default)]
        also_members: Vec<String>,
        #[serde(default)]
        also_hosts: Vec<String>,
        reason: Reason,
    },
    /// Shares a host, with members left out.
    AddHost {
        intro: String,
        #[serde(default)]
        deny: Vec<String>,
    },
    /// Allows a computer member on a host, or not.
    Access {
        host: String,
        member: String,
        allow: bool,
    },
    /// Removes a host everywhere.
    RemoveHost { host: String },
    /// Takes operations another member carried, and says what it lacks.
    Apply(Apply),
    /// This computer as a Sheprd host, its record signed by its own
    /// certificate authority, for a member about to share it.
    Intro,
    /// Forgets the fleet here without signing anything: its log, and the
    /// `authorized_keys` lines and relay records it wrote. For a computer
    /// the fleet removed, or a fleet that is gone (`sheprd fleet scrub`).
    /// `session` is the loopback client port of the fleet SSH session that
    /// asked, if one did: only it may finish reading the answer.
    Scrub {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<u16>,
    },
    /// The access file for plain host `host`, for Sheprd to hand its
    /// agent (`fleet apply`): computed here, so the log never leaves the
    /// daemon. `suspended` is what the agent's `status --json` reports
    /// suspending, which the file settles as the log allows.
    AgentAccess {
        host: String,
        #[serde(default)]
        suspended: std::collections::BTreeMap<
            sheprd_relay_agent::access::Id,
            sheprd_relay_agent::fleet::Suspension,
        >,
    },
    /// The phones waiting to join through this computer, for a person to
    /// admit one with [`Ask::Admit`]; none is ever admitted otherwise.
    Joins,
    /// A shared Sheprd host's current `fleet intro`, read over SSH by a
    /// member syncing it: the member carries its record into the log as a
    /// `HostSeen` when it moved, as a host that is no member cannot sign
    /// one. Its certificate authority's signature is what counts.
    Seen { intro: String },
    /// The hosts removed from the fleet ([`removed_hosts`]): Sheprd still
    /// reaches them, to hand each its removal and nothing else.
    RemovedHosts,
    /// Host ids belonging to removed members ([`removed_member_hosts`]):
    /// each tombstoned member's CA host id and plain SSH host key ids, so
    /// automatic merging never re-invites or re-shares a removed member.
    RemovedMemberHosts,
    /// What the removed `host`, whose heads are `heads`, lacks of its
    /// removal ([`removal_for`]), as an [`Answer::Applied`].
    RemovalFor { host: String, heads: Vec<String> },
    /// Signs a checkpoint covering the current log and prunes superseded
    /// history (`sheprd-remote-control fleet checkpoint`).
    Checkpoint,
    /// Where this computer and the fleet's others take webhooks, answered
    /// in a fleet or not.
    Hooks,
}

/// What the daemon answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    Status {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<Box<super::View>>,
        /// This computer's member id, hex, even while it is in no fleet,
        /// so Sheprd recognizes when a reached fleet already admitted it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
    },
    Bundle {
        bundle: String,
        signature: String,
        /// What this build understands ([`super::exchange::LEVEL`]), for
        /// the member admitting it: missing from a build before levels.
        #[serde(default)]
        level: u8,
    },
    Applied(Applied),
    Done,
    /// [`Ask::Joining`]'s answer.
    Joining(super::bluetooth::Joining),
    /// [`Ask::Intro`]'s answer: a `HostIntro`'s canonical bytes,
    /// base64url.
    Intro {
        intro: String,
    },
    /// [`Ask::RemovedHosts`]'s answer: host ids, hex.
    Hosts {
        hosts: Vec<String>,
    },
    /// [`Ask::AgentAccess`]'s answer: the access file, as the agent reads
    /// it on stdin.
    AgentAccess {
        access: String,
    },
    Joins {
        joins: Vec<Join>,
    },
    /// [`Ask::Checkpoint`]'s answer: whether the log was pruned to a new
    /// checkpoint (`false` when already pruned with no operations to compact).
    Checkpoint {
        pruned: bool,
    },
    /// [`Ask::Hooks`]'s answer.
    Hooks(super::hook_labels::Computers),
}

/// A phone that asked to join through this computer
/// (`POST /api/v2/fleet/join`), kept in memory for a while.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Join {
    /// The joiner's member id, hex.
    pub member: String,
    /// The name in its bundle.
    pub name: String,
    pub kind: Kind,
    /// Its bundle and its signature over [`super::Bundle::join_message`],
    /// base64url, as [`Ask::Admit`] takes them.
    pub bundle: String,
    pub signature: String,
    /// The paired device that asked, as this computer names it.
    pub device: String,
    /// That device's id, which a pairing approved with "Also add to your
    /// fleet" names, so Sheprd admits only the phone just approved.
    pub device_id: crate::control::DeviceId,
    pub received_ms: u64,
}

/// Reads a member id from hex.
pub fn member(text: &str) -> Result<MemberId> {
    MemberId::from_hex(text).ok_or(Error::Encoding)
}

/// Reads a host id from hex.
pub fn host(text: &str) -> Result<HostId> {
    HostId::from_hex(text).ok_or(Error::Encoding)
}

/// Reads a fleet id from hex.
pub fn fleet(text: &str) -> Result<FleetId> {
    FleetId::from_hex(text).ok_or(Error::Encoding)
}

/// Bytes from base64url.
pub fn bytes(text: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).map_err(|_| Error::Encoding)
}

/// Text from bytes, base64url.
#[must_use]
pub fn text(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The next `rev` for an `Access` on `host` and `member`: one above what
/// `state` holds.
#[must_use]
pub fn next_rev(state: &State, host: HostId, member: MemberId) -> u64 {
    state
        .access
        .get(&(host, member))
        .map_or(0, |register| register.rev)
        .saturating_add(1)
}

/// Whether `op` removes `host`: a `HostRemove` of it, or a member's
/// removal that takes it along.
fn removes_host(op: &Op, host: &HostId) -> bool {
    match op.body() {
        Body::HostRemove(removed) => removed == host,
        Body::Remove(remove) => remove.also_hosts.contains(host),
        _ => false,
    }
}

/// Every host a `HostRemove`, or a removal's `also_hosts`, took out of
/// `log` and that it holds no longer: what may still prove itself to a
/// member syncing it, to be handed its removal ([`removal_for`]) and
/// nothing else. A removed member's own host is left out: the member's
/// removal reaches it as a member.
#[must_use]
pub fn removed_hosts(log: &Log) -> Vec<String> {
    let live = &log.state().hosts;
    let mut removed = std::collections::BTreeSet::new();
    for op in log.ops() {
        match op.body() {
            Body::HostRemove(host) => {
                removed.insert(*host);
            }
            Body::Remove(remove) => removed.extend(remove.also_hosts.iter().copied()),
            _ => {}
        }
    }
    removed
        .iter()
        .filter(|host| !live.contains_key(host))
        .map(ToString::to_string)
        .collect()
}

/// Host ids belonging to members removed from `log` (`state.tombstones`)
/// that are no longer live: each tombstoned computer's CA host id and the
/// plain host ids derived from its recorded SSH host keys. Used by
/// automatic merging so a removed member is never auto-invited back or
/// auto-shared as a plain host.
#[must_use]
pub fn removed_member_hosts(log: &Log) -> Vec<String> {
    let state = log.state();
    let mut hosts = std::collections::BTreeSet::new();
    for op in log.ops() {
        let bundle = match op.body() {
            Body::Found(bundle) | Body::Rotate(bundle) => bundle,
            Body::Admit(admit) => &admit.bundle,
            _ => continue,
        };
        if !state.tombstones.contains(&bundle.id()) {
            continue;
        }
        if let Some(intro) = &bundle.host {
            if let Ok(id) = intro.id()
                && !state.hosts.contains_key(&id)
            {
                hosts.insert(id);
            }
            for key in &intro.record.ssh_host_keys {
                let plain = HostId::plain(key);
                if !state.hosts.contains_key(&plain) {
                    hosts.insert(plain);
                }
            }
        }
    }
    hosts.iter().map(ToString::to_string).collect()
}

/// What a host `log` removed, whose heads are `heads`, lacks of its
/// removal: each operation that removes it and the ancestors of those, in
/// graph order, at most [`MAX_ANSWER_BYTES`] of them (`more` when cut).
/// Nothing made after or beside its removal, so a removed host learns
/// nothing more of the fleet. Its `heads` are the removals' ids. Nothing
/// for a host the fleet still holds.
#[must_use]
pub fn removal_for(log: &Log, host: &HostId, heads: &[OpId]) -> Applied {
    let mut applied = Applied {
        fleet: log.fleet().to_string(),
        ..Applied::default()
    };
    if log.state().hosts.contains_key(host) {
        return applied;
    }
    let removals: Vec<OpId> = log
        .ops()
        .filter(|op| removes_host(op, host))
        .map(Op::id)
        .collect();
    // The removals and their ancestors, walked through their parents.
    let mut history = std::collections::BTreeSet::new();
    let mut walk = removals.clone();
    while let Some(id) = walk.pop() {
        if history.insert(id)
            && let Some(op) = log.get(&id)
        {
            walk.extend(op.parents().iter().copied());
        }
    }
    let mut bytes = 0;
    for op in log
        .missing_for(heads)
        .into_iter()
        .filter(|op| history.contains(&op.id()))
    {
        let encoded = op.encode();
        if bytes + encoded.len() > MAX_ANSWER_BYTES {
            applied.more = true;
            break;
        }
        bytes += encoded.len();
        applied.ops.push(URL_SAFE_NO_PAD.encode(encoded));
    }
    applied.heads = removals.iter().map(ToString::to_string).collect();
    applied
}

/// Whether `log` shares `host`, this computer as a Sheprd host the fleet
/// holds (not a member's own host): what a daemon with no fleet that is
/// not admitted checks before taking a log handed to it.
#[must_use]
pub fn shares(log: &Log, host: &HostId) -> bool {
    log.state()
        .hosts
        .get(host)
        .is_some_and(|shared| shared.intro.kind == HostKind::Sheprd)
}

/// Whether `log` admits `member`: what a daemon with no fleet checks
/// before taking a log handed to it, so it joins only a fleet that a
/// member admitted it to.
#[must_use]
pub fn admits(log: &Log, member: &MemberId) -> bool {
    log.is_member(member)
        && log
            .ops()
            .any(|op| matches!(op.body(), Body::Admit(admit) if admit.bundle.id() == *member))
}
