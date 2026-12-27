//! Measures whether two computers on different networks can reach each
//! other over UDP without a relay (`docs/hole-punching-plan.md`, stage 0):
//!
//! ```text
//! punch [--local] [--megabytes N] -- ssh HOST /path/to/punch answer
//! punch [--local] [--megabytes N] --stdio     (result on stderr)
//! ```
//!
//! The command runs this program's `answer` side on the other computer; its
//! stdin and stdout only swap addresses, so any way of running a command
//! there will do; `--stdio` leaves joining the two to the caller. Each side asks public STUN servers for its own public
//! address, then both send to the other's at once from that same socket.
//! Prints one line of JSON: whether they met, how long it took, the round
//! trip, and the throughput. It carries only zeros, and changes nothing on
//! either computer. `--local` also tries local addresses, to test this
//! program itself.

use anyhow::{Context as _, Result, bail};
use quinn::{ClientConfig, Connection, Endpoint, EndpointConfig, TokioRuntime, TransportConfig};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use sheprd_relay::{endpoint, pin, wire::ALPN};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs as _, UdpSocket},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader},
    task::JoinSet,
};

/// Different operators at different addresses: a NAT that gives each its own
/// port cannot be punched by address alone.
const STUN: [&str; 3] = [
    "stun.l.google.com:19302",
    "stun.cloudflare.com:3478",
    "stun.nextcloud.com:3478",
];
const COOKIE: u32 = 0x2112_A442;
/// How long the two sides try to meet.
const PUNCH: Duration = Duration::from_secs(10);
/// How often each side sends to the other's addresses to open its own NAT.
const OPEN_EVERY: Duration = Duration::from_millis(50);
/// The longest one direction's throughput is measured.
const LOAD: Duration = Duration::from_secs(5);
const PINGS: usize = 20;
const MAX_CANDIDATES: usize = 8;

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut local, mut megabytes) = (false, 20u64);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "answer" => return answer().await,
            "--local" => local = true,
            "--megabytes" => megabytes = args.next().context("--megabytes N")?.parse()?,
            "--stdio" => {
                let (theirs, ours) = (tokio::io::stdin(), tokio::io::stdout());
                eprintln!("{}", ask(theirs, ours, local, megabytes).await?);
                // A read of stdin still waiting would hold the runtime.
                std::process::exit(0);
            }
            "--" => {
                let command: Vec<String> = args.collect();
                let (program, args) = command.split_first().context("no command after --")?;
                let mut other = tokio::process::Command::new(program)
                    .args(args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()?;
                let ours = other.stdin.take().context("no stdin")?;
                let theirs = other.stdout.take().context("no stdout")?;
                println!("{}", ask(theirs, ours, local, megabytes).await?);
                let _ = tokio::time::timeout(Duration::from_secs(3), other.wait()).await;
                return Ok(());
            }
            other => bail!("unknown argument {other}"),
        }
    }
    bail!("usage: punch [--local] [--megabytes N] -- COMMAND that runs `punch answer` elsewhere")
}

/// One side's socket: what it tells the other, and how it opens its NAT.
struct Side {
    endpoint: Endpoint,
    offer: Value,
    /// The same socket as `endpoint`'s, for packets outside QUIC.
    raw: UdpSocket,
    /// Why this computer refused to send to an address, such as a firewall
    /// or macOS's Local Network permission: not the network's doing.
    refused: Arc<OnceLock<String>>,
    v6: bool,
}

impl Side {
    async fn open(local: bool) -> Result<Self> {
        tokio::task::spawn_blocking(move || Self::open_now(local)).await?
    }

    fn open_now(local: bool) -> Result<Self> {
        let _runtime = tokio::runtime::Handle::current().enter();
        // Both families on one socket where the system has IPv6.
        let (socket, v6) = match UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)) {
            Ok(socket) => (socket, true),
            Err(_) => (UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?, false),
        };
        let port = socket.local_addr()?.port();
        let mapped: Vec<Option<SocketAddr>> = STUN
            .iter()
            .map(|server| stun(&socket, server, v6))
            .collect();
        let mut candidates: Vec<SocketAddr> = mapped.iter().flatten().copied().collect();
        // A global IPv6 address needs no translation, only an open firewall.
        if let Some(address) = source("[2606:4700:4700::1111]:53") {
            candidates.push(SocketAddr::new(address, port));
        }
        if local && let Some(address) = source("1.1.1.1:53") {
            candidates.push(SocketAddr::new(address, port));
        }
        candidates.sort();
        candidates.dedup();
        candidates.truncate(MAX_CANDIDATES);

        let (server, pin) = identity()?;
        let offer = json!({
            "candidates": candidates,
            "nat": nat(&mapped),
            "pin": endpoint::encode_pin(&pin),
            "port_kept": mapped.iter().flatten().all(|address| address.port() == port),
        });
        let raw = socket.try_clone()?;
        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server),
            socket,
            Arc::new(TokioRuntime),
        )?;
        Ok(Self {
            endpoint,
            offer,
            raw,
            refused: Arc::default(),
            v6,
        })
    }

    /// Meets the side that sent `offer`: both dial and both accept, and each
    /// connection made either way is sent to `met`.
    fn meet(
        &self,
        offer: &Value,
        met: &tokio::sync::mpsc::Sender<Connection>,
    ) -> Result<JoinSet<()>> {
        let candidates: Vec<SocketAddr> = serde_json::from_value(offer["candidates"].clone())?;
        let candidates: Vec<SocketAddr> = candidates
            .into_iter()
            .take(MAX_CANDIDATES)
            .filter(|address| self.v6 || address.is_ipv4())
            .map(|address| family(address, self.v6))
            .collect();
        let pin = offer["pin"]
            .as_str()
            .and_then(endpoint::decode_pin)
            .context("no pin")?;
        let mut config = ClientConfig::new(Arc::new(pin::client_crypto(pin)?));
        config.transport_config(transport()?);

        let mut tasks = JoinSet::new();
        let (raw, targets) = (self.raw.try_clone()?, candidates.clone());
        let refused = Arc::clone(&self.refused);
        // macOS reports a refusal on a plain IPv4 socket, after a send or
        // two, but drops the same packets silently on one that carries both
        // families.
        let plain = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        plain.set_nonblocking(true)?;
        tasks.spawn(async move {
            // Not QUIC: the other side drops it. It only opens this NAT.
            loop {
                for target in &targets {
                    let ip = target.ip().to_canonical();
                    let tested = match ip {
                        IpAddr::V4(_) => plain.send_to(&[0], (ip, target.port())),
                        IpAddr::V6(_) => Ok(0),
                    };
                    for sent in [raw.send_to(&[0], target), tested] {
                        if let Err(error) = sent
                            && error.kind() != std::io::ErrorKind::WouldBlock
                        {
                            let _ = refused.set(error.to_string());
                        }
                    }
                }
                tokio::time::sleep(OPEN_EVERY).await;
            }
        });
        let (endpoint, sender) = (self.endpoint.clone(), met.clone());
        tasks.spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let sender = sender.clone();
                tokio::spawn(async move {
                    if let Ok(connection) = incoming.await {
                        let _ = sender.send(connection).await;
                    }
                });
            }
        });
        for target in candidates {
            let dial = self
                .endpoint
                .connect_with(config.clone(), target, pin::SERVER_NAME);
            let sender = met.clone();
            tasks.spawn(async move {
                if let Ok(dial) = dial
                    && let Ok(connection) = dial.await
                {
                    let _ = sender.send(connection).await;
                }
            });
        }
        Ok(tasks)
    }
}

/// A certificate for this run alone, and the pin the other side checks.
fn identity() -> Result<(quinn::ServerConfig, pin::Pin)> {
    let made = rcgen::generate_simple_self_signed([pin::SERVER_NAME.to_owned()])?;
    let certificate = made.cert.der().clone();
    let pin = Sha256::digest(&certificate).into();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(made.signing_key.serialize_der());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key.into())?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    server.transport_config(transport()?);
    Ok((server, pin))
}

fn transport() -> Result<Arc<TransportConfig>> {
    let mut transport = TransportConfig::default();
    transport
        // Lost first packets are expected here: send them again soon.
        .initial_rtt(Duration::from_millis(50))
        .keep_alive_interval(Some(Duration::from_secs(2)))
        .max_idle_timeout(Some(PUNCH.try_into()?))
        // Room for a fast, distant path: 50 MB/s at 150 ms.
        .stream_receive_window(quinn::VarInt::from_u32(8 * 1024 * 1024))
        .send_window(8 * 1024 * 1024);
    Ok(Arc::new(transport))
}

/// `address` as a socket of this family takes it.
fn family(address: SocketAddr, v6: bool) -> SocketAddr {
    match address.ip() {
        IpAddr::V4(ip) if v6 => SocketAddr::new(ip.to_ipv6_mapped().into(), address.port()),
        _ => address,
    }
}

/// The address this computer would reach `target` from; sends nothing.
fn source(target: &str) -> Option<IpAddr> {
    let any = if target.starts_with('[') {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(any).ok()?;
    socket.connect(target).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// How the NAT maps this socket: what decides whether punching can work.
fn nat(mapped: &[Option<SocketAddr>]) -> &'static str {
    let mut seen: Vec<SocketAddr> = mapped.iter().flatten().copied().collect();
    let answers = seen.len();
    seen.sort();
    seen.dedup();
    match (answers, seen.len()) {
        (0, _) => "no answer: UDP may be blocked",
        (1, _) => "unknown: one server answered",
        (_, 1) => "same port for every destination",
        _ => "another port per destination",
    }
}

/// This socket's public IPv4 address, as `server` sees it.
fn stun(socket: &UdpSocket, server: &str, v6: bool) -> Option<SocketAddr> {
    let server = server.to_socket_addrs().ok()?.find(SocketAddr::is_ipv4)?;
    let mut request = [0; 20];
    request[..2].copy_from_slice(&1u16.to_be_bytes());
    request[4..8].copy_from_slice(&COOKIE.to_be_bytes());
    getrandom::fill(&mut request[8..]).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_millis(700)))
        .ok()?;
    let mut answer = [0; 1024];
    for _ in 0..3 {
        socket.send_to(&request, family(server, v6)).ok()?;
        while let Ok((length, _)) = socket.recv_from(&mut answer) {
            let answer = &answer[..length];
            if answer.get(8..20) == Some(&request[8..]) {
                return mapped_address(answer);
            }
        }
    }
    None
}

/// XOR-MAPPED-ADDRESS (RFC 8489, 14.2), IPv4.
fn mapped_address(answer: &[u8]) -> Option<SocketAddr> {
    let mut rest = answer.get(20..)?;
    loop {
        let kind = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
        let length = usize::from(u16::from_be_bytes(rest.get(2..4)?.try_into().ok()?));
        let value = rest.get(4..4 + length)?;
        if kind == 0x20 && value.get(1) == Some(&1) {
            let port = u16::from_be_bytes(value.get(2..4)?.try_into().ok()?);
            let ip = u32::from_be_bytes(value.get(4..8)?.try_into().ok()?);
            return Some(SocketAddr::new(
                Ipv4Addr::from(ip ^ COOKIE).into(),
                port ^ 0x2112,
            ));
        }
        rest = rest.get(4 + length.next_multiple_of(4)..)?;
    }
}

/// The other computer's side: swaps offers over stdio, then serves pings and
/// loads until the asking side is done.
async fn answer() -> Result<()> {
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let ask: Value = serde_json::from_str(&stdin.next_line().await?.context("no offer")?)?;
    let side = Side::open(ask["local"].as_bool().unwrap_or(false)).await?;
    println!("{}", side.offer);
    let go: Value = serde_json::from_str(&stdin.next_line().await?.context("no offer")?)?;
    let (met, mut meeting) = tokio::sync::mpsc::channel(32);
    let _tasks = side.meet(&go, &met)?;
    let served = async {
        while let Some(connection) = meeting.recv().await {
            tokio::spawn(serve(connection));
        }
    };
    tokio::select! {
        () = served => {}
        // The asking side closes stdin when it is done.
        _ = stdin.next_line() => {}
        () = tokio::time::sleep(Duration::from_secs(60)) => {}
    }
    Ok(())
}

async fn serve(connection: Connection) {
    while let Ok((mut send, mut recv)) = connection.accept_bi().await {
        tokio::spawn(async move {
            let mut kind = [0; 9];
            recv.read_exact(&mut kind).await?;
            let bytes = u64::from_be_bytes(kind[1..].try_into()?);
            match kind[0] {
                b'd' => load(&mut send, bytes).await?,
                _ => {
                    let read = drain(&mut recv).await?;
                    send.write_all(&read.to_be_bytes()).await?;
                }
            }
            send.finish()?;
            anyhow::Ok(())
        });
    }
}

/// Sends zeros for [`LOAD`], or until `bytes` were sent.
async fn load(send: &mut quinn::SendStream, bytes: u64) -> Result<()> {
    let (chunk, until) = (vec![0; 64 * 1024], Instant::now() + LOAD);
    let mut sent = 0;
    while sent < bytes && Instant::now() < until {
        send.write_all(&chunk).await?;
        sent += chunk.len() as u64;
    }
    Ok(())
}

async fn drain(recv: &mut quinn::RecvStream) -> Result<u64> {
    let mut read = 0;
    while let Some(chunk) = recv.read_chunk(usize::MAX, true).await? {
        read += chunk.bytes.len() as u64;
    }
    Ok(read)
}

/// One request on its own stream: `kind`, then `bytes`.
async fn request(
    connection: &Connection,
    kind: u8,
    bytes: u64,
) -> Result<(quinn::SendStream, quinn::RecvStream)> {
    let (mut send, recv) = connection.open_bi().await?;
    let mut header = [kind; 9];
    header[1..].copy_from_slice(&bytes.to_be_bytes());
    send.write_all(&header).await?;
    Ok((send, recv))
}

async fn ask(
    theirs: impl AsyncRead + Unpin,
    mut to_other: impl AsyncWrite + Unpin,
    local: bool,
    megabytes: u64,
) -> Result<Value> {
    let mut from_other = BufReader::new(theirs).lines();
    let line = format!("{}\n", json!({ "local": local }));
    to_other.write_all(line.as_bytes()).await?;
    to_other.flush().await?;
    let (side, theirs) = tokio::join!(
        Side::open(local),
        tokio::time::timeout(Duration::from_secs(60), from_other.next_line()),
    );
    let side = side?;
    let theirs: Value = serde_json::from_str(&theirs??.context("the other side did not start")?)?;
    to_other
        .write_all(format!("{}\n", side.offer).as_bytes())
        .await?;
    to_other.flush().await?;

    let started = Instant::now();
    let (met, mut meeting) = tokio::sync::mpsc::channel(32);
    let mut tasks = side.meet(&side_offer(&theirs), &met)?;
    let mut result = json!({
        "direct": false,
        "here": summary(&side.offer),
        "there": summary(&theirs),
        "same_public_address": shares_address(&side.offer, &theirs),
    });
    if let Ok(Some(connection)) = tokio::time::timeout(PUNCH, meeting.recv()).await {
        result["direct"] = true.into();
        result["open_ms"] = millis(started.elapsed());
        result["over_ipv6"] =
            matches!(connection.remote_address().ip(), IpAddr::V6(ip) if ip.to_ipv4_mapped().is_none()).into();
        tasks.abort_all();
        measure(
            &connection,
            megabytes.clamp(1, 200) * 1_000_000,
            &mut result,
        )
        .await?;
        // Every connection: both sides dialed, so there can be several.
        side.endpoint.close(0u32.into(), b"");
        let _ = tokio::time::timeout(Duration::from_secs(1), side.endpoint.wait_idle()).await;
    }
    if let Some(error) = side.refused.get() {
        result["send_refused"] = error.as_str().into();
    }
    Ok(result)
}

/// The other side's offer as [`Side::meet`] reads it.
fn side_offer(theirs: &Value) -> Value {
    json!({ "candidates": theirs["candidates"], "pin": theirs["pin"] })
}

/// What to print of an offer: never an address, so results can be shared.
fn summary(offer: &Value) -> Value {
    json!({ "nat": offer["nat"], "port_kept": offer["port_kept"] })
}

fn shares_address(here: &Value, there: &Value) -> bool {
    let addresses = |offer: &Value| -> Vec<IpAddr> {
        serde_json::from_value::<Vec<SocketAddr>>(offer["candidates"].clone())
            .unwrap_or_default()
            .iter()
            .map(SocketAddr::ip)
            .collect()
    };
    let there = addresses(there);
    addresses(here)
        .iter()
        .any(|address| there.contains(address))
}

fn millis(elapsed: Duration) -> Value {
    ((elapsed.as_secs_f64() * 10_000.0).round() / 10.0).into()
}

async fn measure(connection: &Connection, bytes: u64, result: &mut Value) -> Result<()> {
    let mut pings = Vec::with_capacity(PINGS);
    for _ in 0..PINGS {
        let sent = Instant::now();
        let (mut send, mut recv) = request(connection, b'u', 0).await?;
        send.finish()?;
        drain(&mut recv).await?;
        pings.push(sent.elapsed());
    }
    pings.sort();
    result["rtt_ms"] = millis(pings[PINGS / 2]);
    result["rtt_worst_ms"] = millis(pings[PINGS - 1]);

    let started = Instant::now();
    let (mut send, mut recv) = request(connection, b'u', 0).await?;
    load(&mut send, bytes).await?;
    send.finish()?;
    let mut count = [0; 8];
    recv.read_exact(&mut count).await?;
    result["up_mb_s"] = rate(u64::from_be_bytes(count), started.elapsed());

    let started = Instant::now();
    let (mut send, mut recv) = request(connection, b'd', bytes).await?;
    send.finish()?;
    let read = drain(&mut recv).await?;
    result["down_mb_s"] = rate(read, started.elapsed());
    Ok(())
}

#[allow(clippy::cast_precision_loss)]
fn rate(bytes: u64, elapsed: Duration) -> Value {
    let rate = bytes as f64 / 1_000_000.0 / elapsed.as_secs_f64();
    ((rate * 10.0).round() / 10.0).into()
}
