//! The web zone's DNS: a small authoritative server for one zone and
//! nothing else. It never recurses and answers only what web shares need:
//!
//! | Name | Answers |
//! | --- | --- |
//! | `ZONE` | SOA, NS (`ns.ZONE`), CAA (Let's Encrypt, DNS-01 only) |
//! | `ns.ZONE` | A, AAAA: the relay's addresses |
//! | `SHARE.HOST.ZONE` | A, AAAA: the relay's addresses |
//! | `_acme-challenge.HOST.ZONE` | TXT: the value `HOST`'s listener set, while fresh |
//! | `HOST.ZONE` | nothing, but it exists |
//!
//! Every share name of a valid host resolves, whether or not its listener
//! is online, so DNS does not tell who is. Other names in the zone are
//! NXDOMAIN, and names outside it are REFUSED. Answers are small, about
//! the size of the question, so the server is a poor amplifier; each
//! address is still limited in how often it may ask.

use super::{ACME_LABEL, HostLabel, Zone, is_label};
use crate::{bucket::Outcome, hub::Hub, metrics::Kind};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    time::timeout,
};

const A: u16 = 1;
const NS: u16 = 2;
const SOA: u16 = 6;
const TXT: u16 = 16;
const AAAA: u16 = 28;
const CAA: u16 = 257;
const ANY: u16 = 255;
const IN: u16 = 1;

const NOERROR: u8 = 0;
const FORMERR: u8 = 1;
const NXDOMAIN: u8 = 3;
const NOTIMP: u8 = 4;
const REFUSED: u8 = 5;

/// Addresses are kept a while; challenges barely, so a new one shows at once.
const ADDRESS_TTL: u32 = 300;
const ACME_TTL: u32 = 10;
const ZONE_TTL: u32 = 3_600;
/// How long a resolver keeps a negative answer (the SOA minimum).
const NEGATIVE_TTL: u32 = 60;
/// The largest answer over UDP without EDNS.
const UDP_MAX: usize = 512;
/// The largest query read.
const MAX_QUERY: usize = 512;
/// How long a TCP client may stay quiet between queries.
const TCP_IDLE: Duration = Duration::from_secs(10);
/// The CAA value served at the zone: only Let's Encrypt, and only by
/// DNS-01, which only the host's own listener can answer.
pub const CAA_ISSUER: &str = "letsencrypt.org; validationmethods=dns-01";

/// What the zone's server knows.
#[derive(Clone, Debug)]
pub struct Authority {
    pub hub: Arc<Hub>,
    pub zone: Zone,
    /// What `ns.ZONE` and share names resolve to.
    pub addresses: Vec<IpAddr>,
}

/// One resource record to write, its name given as an offset to point at
/// or as text.
enum Owner<'a> {
    Question,
    Name(&'a str),
}

struct Record<'a> {
    owner: Owner<'a>,
    kind: u16,
    ttl: u32,
    data: Vec<u8>,
}

impl Authority {
    /// The answer to `query`, or `None` when it is not worth one: a
    /// response, or too short to hold a header.
    #[must_use]
    pub fn answer(&self, query: &[u8]) -> Option<Vec<u8>> {
        let header = query.get(..12)?;
        if header[2] & 0x80 != 0 {
            return None;
        }
        let opcode = (header[2] >> 3) & 0x0f;
        let questions = u16::from_be_bytes([header[4], header[5]]);
        if opcode != 0 {
            return Some(reply(header, None, NOTIMP, false, &[], &[]));
        }
        let Some((name, end)) = (questions == 1).then(|| question_name(query)).flatten() else {
            return Some(reply(header, None, FORMERR, false, &[], &[]));
        };
        let Some(fields) = query.get(end..end + 4) else {
            return Some(reply(header, None, FORMERR, false, &[], &[]));
        };
        let question = &query[12..end + 4];
        let kind = u16::from_be_bytes([fields[0], fields[1]]);
        let class = u16::from_be_bytes([fields[2], fields[3]]);
        let Some(labels) = self.zone.labels_under(&name) else {
            return Some(reply(header, Some(question), REFUSED, false, &[], &[]));
        };
        if class != IN {
            return Some(reply(header, Some(question), REFUSED, true, &[], &[]));
        }
        let soa = self.soa();
        let (code, answers) = self.lookup(&labels, kind);
        let authority: &[Record<'_>] = if answers.is_empty() { &soa } else { &[] };
        Some(reply(
            header,
            Some(question),
            code,
            true,
            &answers,
            authority,
        ))
    }

    /// What `labels` under the zone hold of `kind`.
    fn lookup(&self, labels: &[&str], kind: u16) -> (u8, Vec<Record<'_>>) {
        let lower: Vec<String> = labels
            .iter()
            .map(|label| label.to_ascii_lowercase())
            .collect();
        let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
        match lower.as_slice() {
            [] => (NOERROR, self.apex(kind)),
            ["ns"] => (NOERROR, self.addresses(kind)),
            [host] if HostLabel::parse(host).is_some() => (NOERROR, Vec::new()),
            [ACME_LABEL, host] => match HostLabel::parse(host) {
                Some(host) if kind == TXT || kind == ANY => {
                    let value = self.hub.acme_value(&host);
                    (
                        NOERROR,
                        value
                            .map(|value| txt(value.as_bytes()))
                            .into_iter()
                            .collect(),
                    )
                }
                Some(_) => (NOERROR, Vec::new()),
                None => (NXDOMAIN, Vec::new()),
            },
            [share, host] if is_label(share) && HostLabel::parse(host).is_some() => {
                (NOERROR, self.addresses(kind))
            }
            _ => (NXDOMAIN, Vec::new()),
        }
    }

    fn apex(&self, kind: u16) -> Vec<Record<'_>> {
        match kind {
            SOA | ANY => self.soa(),
            NS => vec![Record {
                owner: Owner::Question,
                kind: NS,
                ttl: ZONE_TTL,
                data: encode_name(&self.ns()),
            }],
            CAA => {
                let mut data = vec![0, 5];
                data.extend_from_slice(b"issue");
                data.extend_from_slice(CAA_ISSUER.as_bytes());
                vec![Record {
                    owner: Owner::Question,
                    kind: CAA,
                    ttl: ZONE_TTL,
                    data,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn addresses(&self, kind: u16) -> Vec<Record<'_>> {
        self.addresses
            .iter()
            .filter_map(|address| match (address, kind) {
                (IpAddr::V4(ip), A | ANY) => Some((A, ip.octets().to_vec())),
                (IpAddr::V6(ip), AAAA | ANY) => Some((AAAA, ip.octets().to_vec())),
                _ => None,
            })
            .map(|(kind, data)| Record {
                owner: Owner::Question,
                kind,
                ttl: ADDRESS_TTL,
                data,
            })
            .collect()
    }

    fn ns(&self) -> String {
        format!("ns.{}", self.zone)
    }

    /// The zone's SOA, owned by the zone's name.
    fn soa(&self) -> Vec<Record<'_>> {
        let mut data = encode_name(&self.ns());
        data.extend(encode_name(&format!("hostmaster.{}", self.zone)));
        for field in [1, 3_600, 600, 86_400, NEGATIVE_TTL] {
            data.extend_from_slice(&u32::to_be_bytes(field));
        }
        vec![Record {
            owner: Owner::Name(self.zone.as_str()),
            kind: SOA,
            ttl: NEGATIVE_TTL,
            data,
        }]
    }
}

fn txt(value: &[u8]) -> Record<'static> {
    let mut data = Vec::with_capacity(value.len() + 1);
    // One character-string: values are 43 bytes, under 255.
    data.push(u8::try_from(value.len()).unwrap_or(u8::MAX));
    data.extend_from_slice(&value[..value.len().min(255)]);
    Record {
        owner: Owner::Question,
        kind: TXT,
        ttl: ACME_TTL,
        data,
    }
}

/// The question's name, lowercased and dotted, and where its type starts.
/// Compression is refused: a query has nothing to point back at.
fn question_name(query: &[u8]) -> Option<(String, usize)> {
    let mut at = 12;
    let mut labels = Vec::new();
    loop {
        let length = usize::from(*query.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        if length > 63 {
            return None;
        }
        let label = query.get(at..at + length)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        at += length;
        if at > 12 + 255 {
            return None;
        }
    }
    Some((labels.join("."), at))
}

fn encode_name(name: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(name.len() + 2);
    for label in name.split('.').filter(|label| !label.is_empty()) {
        bytes.push(u8::try_from(label.len()).unwrap_or(63));
        bytes.extend_from_slice(label.as_bytes());
    }
    bytes.push(0);
    bytes
}

/// A response to `header`, echoing `question` as it was asked.
fn reply(
    header: &[u8],
    question: Option<&[u8]>,
    code: u8,
    authoritative: bool,
    answers: &[Record<'_>],
    authority: &[Record<'_>],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(&header[..2]);
    // QR, the query's opcode, AA, and its RD; RA stays clear.
    out.push(0x80 | (header[2] & 0x79) | if authoritative { 0x04 } else { 0 });
    out.push(code & 0x0f);
    let count = |records: &[Record<'_>]| u16::try_from(records.len()).unwrap_or(0);
    out.extend_from_slice(&u16::from(question.is_some()).to_be_bytes());
    out.extend_from_slice(&count(answers).to_be_bytes());
    out.extend_from_slice(&count(authority).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    if let Some(question) = question {
        out.extend_from_slice(question);
    }
    for record in answers.iter().chain(authority) {
        match record.owner {
            // A pointer to the question's name, right after the header.
            Owner::Question => out.extend_from_slice(&[0xc0, 12]),
            Owner::Name(name) => out.extend(encode_name(name)),
        }
        out.extend_from_slice(&record.kind.to_be_bytes());
        out.extend_from_slice(&IN.to_be_bytes());
        out.extend_from_slice(&record.ttl.to_be_bytes());
        out.extend_from_slice(&u16::try_from(record.data.len()).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(&record.data);
    }
    out
}

/// Answers over UDP until the socket fails.
pub async fn serve_udp(socket: UdpSocket, authority: Arc<Authority>) {
    let mut buffer = [0; MAX_QUERY];
    loop {
        let Ok((count, peer)) = socket.recv_from(&mut buffer).await else {
            tokio::time::sleep(Duration::from_millis(10)).await;
            continue;
        };
        let query = &buffer[..count];
        if authority.hub.is_banned(peer.ip()) {
            continue;
        }
        let Some(mut answer) = authority.answer(query) else {
            continue;
        };
        // A UDP source can be forged, so being over the limit cannot mean
        // silence: whoever forged a resolver's or a CA's address would
        // silence it. Instead the answer is cut to the question with TC
        // set, no larger than what was asked, and a real client asks again
        // over TCP, where its address is proven and the limit holds.
        let over = authority.hub.allow_lookup(peer.ip()) != Outcome::Allowed;
        if over || answer.len() > UDP_MAX {
            truncate(query, &mut answer);
        }
        let _ = socket.send_to(&answer, peer).await;
    }
}

/// Cuts `answer` to its header and question, with TC set and no records.
pub(crate) fn truncate(query: &[u8], answer: &mut Vec<u8>) {
    let asked = u16::from_be_bytes([answer[4], answer[5]]) == 1;
    let keep = match question_name(query) {
        Some((_, end)) if asked && answer.len() >= end + 4 => end + 4,
        _ => {
            answer[4..6].fill(0);
            12
        }
    };
    answer.truncate(keep);
    answer[2] |= 0x02;
    answer[6..12].fill(0);
}

/// Answers over TCP until the listener fails.
pub async fn serve_tcp(listener: TcpListener, authority: Arc<Authority>) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(10)).await;
            continue;
        };
        let authority = Arc::clone(&authority);
        tokio::spawn(async move { authority.connection(stream, peer).await });
    }
}

impl Authority {
    /// Whether `peer` may ask over TCP now, from TCP's own allowance.
    fn allowed(&self, peer: SocketAddr) -> bool {
        !self.hub.is_banned(peer.ip()) && self.hub.allow_tcp_lookup(peer.ip()) == Outcome::Allowed
    }

    async fn connection(&self, stream: TcpStream, peer: SocketAddr) {
        self.connection_with_idle(stream, peer, TCP_IDLE).await;
    }

    pub(crate) async fn connection_with_idle<S>(
        &self,
        mut stream: S,
        peer: SocketAddr,
        idle: Duration,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let Ok(_permit) = self.hub.admit(peer.ip(), Kind::Web) else {
            return;
        };
        loop {
            let mut length = [0; 2];
            if !matches!(
                timeout(idle, stream.read_exact(&mut length)).await,
                Ok(Ok(_))
            ) {
                return;
            }
            let length = usize::from(u16::from_be_bytes(length));
            if length > MAX_QUERY || !self.allowed(peer) {
                return;
            }
            let mut query = vec![0; length];
            if !matches!(
                timeout(idle, stream.read_exact(&mut query)).await,
                Ok(Ok(_))
            ) {
                return;
            }
            let Some(answer) = self.answer(&query) else {
                return;
            };
            let Ok(size) = u16::try_from(answer.len()) else {
                return;
            };
            let framed = [&size.to_be_bytes()[..], &answer].concat();
            if !matches!(timeout(idle, stream.write_all(&framed)).await, Ok(Ok(()))) {
                return;
            }
        }
    }
}
